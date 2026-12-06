//! Bridge state from the stored room state, and `m.bridge` parsing (design,
//! "Bridge state" in "Matrix adapter").

use matrix_sdk::{
    Room,
    deserialized_responses::RawAnySyncOrStrippedState,
    ruma::{OwnedUserId, UserId, events::StateEventType},
};
use mxt_core::room::{BridgeInfo, BridgedChannel};
use serde_json::Value;

use crate::Error;

const M_BRIDGE: &str = "m.bridge";
const HALF_SHOT_BRIDGE: &str = "uk.half-shot.bridge";
/// The room type keys mautrix bridges add to their bridge state, the newer
/// first.
const ROOM_TYPE_KEYS: [&str; 2] = ["com.beeper.room_type.v2", "com.beeper.room_type"];

/// What a room's bridge state says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Bridge {
    pub info: BridgeInfo,
    /// The bridge's bot (`bridgebot`), which is a member of the rooms it
    /// bridges, direct messages included.
    pub bot: Option<OwnedUserId>,
    /// The room type the bridge declares; `None` when it declares none, as
    /// mautrix bridges do for ordinary channels.
    pub room_type: Option<RoomType>,
    /// The IDs of the bridge state events (MSC2346), `m.bridge` events
    /// first, each distinct one once; see `parse_bridge`.
    pub channels: Vec<BridgedChannel>,
}

/// A room type from `com.beeper.room_type.v2` (`dm`, `group_dm` or `space`
/// in mautrix bridges), else from `com.beeper.room_type` (`dm` for direct
/// and group direct messages).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RoomType {
    Dm,
    GroupDm,
    /// `space`, or a type mxt does not know.
    Other,
}

/// The room's bridge from its `m.bridge` and `uk.half-shot.bridge` state,
/// which classic sync delivers in full; `None` when the room has no bridge.
pub(crate) async fn bridge(room: &Room) -> Result<Option<Bridge>, Error> {
    let mut events = Vec::new();
    for event_type in [M_BRIDGE, HALF_SHOT_BRIDGE] {
        for raw in room
            .get_state_events(StateEventType::from(event_type))
            .await?
        {
            if let Some(content) = content(&raw) {
                events.push((event_type, content));
            }
        }
    }
    Ok(room_bridge(
        events
            .iter()
            .map(|(event_type, content)| (*event_type, content)),
    ))
}

fn content(raw: &RawAnySyncOrStrippedState) -> Option<Value> {
    match raw {
        RawAnySyncOrStrippedState::Sync(raw) => raw.get_field("content"),
        RawAnySyncOrStrippedState::Stripped(raw) => raw.get_field("content"),
    }
    .ok()
    .flatten()
}

/// One room's bridge from its bridge state events: the first network and
/// the first protocol display name, the first bridge bot and the first room
/// type, `m.bridge` events before `uk.half-shot.bridge` ones, and the
/// channels of all of them in that order, each distinct one once: mautrix
/// bridges send both types with the same content. `None` when no event has
/// content; a bridge removes its state by emptying it.
fn room_bridge<'a>(events: impl Iterator<Item = (&'a str, &'a Value)>) -> Option<Bridge> {
    let mut bridges: Vec<(bool, Bridge)> = events
        .filter(|(_, content)| content.as_object().is_some_and(|c| !c.is_empty()))
        .filter_map(|(event_type, content)| match event_type {
            M_BRIDGE => Some((false, parse_bridge(content))),
            HALF_SHOT_BRIDGE => Some((true, parse_bridge(content))),
            _ => None,
        })
        .collect();
    if bridges.is_empty() {
        return None;
    }
    // Stable, so events of one type keep the store's order.
    bridges.sort_by_key(|(half_shot, _)| *half_shot);
    let first = |field: fn(&BridgeInfo) -> &Option<String>| {
        bridges
            .iter()
            .find_map(|(_, bridge)| field(&bridge.info).clone())
    };
    let mut channels: Vec<BridgedChannel> = Vec::new();
    for channel in bridges.iter().flat_map(|(_, bridge)| &bridge.channels) {
        if !channels.contains(channel) {
            channels.push(channel.clone());
        }
    }
    Some(Bridge {
        info: BridgeInfo {
            network: first(|info| &info.network),
            protocol: first(|info| &info.protocol),
        },
        bot: bridges.iter().find_map(|(_, bridge)| bridge.bot.clone()),
        room_type: bridges.iter().find_map(|(_, bridge)| bridge.room_type),
        channels,
    })
}

/// `content.network.displayname`, `content.protocol.displayname`,
/// `content.bridgebot`, the room type, and the channel of an `m.bridge` or
/// `uk.half-shot.bridge` state event's content. Blank names, blank room
/// types and invalid user IDs count as missing. The channel holds the `id`s
/// of `protocol`, `network` and `channel` (MSC2346), strings, a blank one
/// counting as missing; there is one only with a protocol and a channel.
fn parse_bridge(content: &Value) -> Bridge {
    let section = |key: &str, field: &str| {
        content
            .get(key)?
            .get(field)?
            .as_str()
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned)
    };
    let channels = match (section("protocol", "id"), section("channel", "id")) {
        (Some(protocol), Some(channel)) => vec![BridgedChannel {
            protocol,
            network: section("network", "id"),
            channel,
        }],
        _ => Vec::new(),
    };
    Bridge {
        info: BridgeInfo {
            network: section("network", "displayname"),
            protocol: section("protocol", "displayname"),
        },
        bot: content
            .get("bridgebot")
            .and_then(Value::as_str)
            .and_then(|bot| UserId::parse(bot).ok()),
        room_type: ROOM_TYPE_KEYS
            .iter()
            .find_map(|key| {
                content
                    .get(key)?
                    .as_str()
                    .filter(|room_type| !room_type.trim().is_empty())
            })
            .map(|room_type| match room_type {
                "dm" => RoomType::Dm,
                "group_dm" => RoomType::GroupDm,
                _ => RoomType::Other,
            }),
        channels,
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::owned_user_id;
    use serde_json::json;

    use super::*;

    fn info(network: Option<&str>, protocol: Option<&str>) -> Bridge {
        Bridge {
            info: BridgeInfo {
                network: network.map(Into::into),
                protocol: protocol.map(Into::into),
            },
            bot: None,
            room_type: None,
            channels: Vec::new(),
        }
    }

    fn channel(protocol: &str, network: Option<&str>, channel: &str) -> BridgedChannel {
        BridgedChannel {
            protocol: protocol.into(),
            network: network.map(Into::into),
            channel: channel.into(),
        }
    }

    const GUILD: &str = "81384788765712384";
    const GENERAL: &str = "81384788765712385";

    /// An `m.bridge` content in mautrix-discord's shape (`getBridgeInfo`,
    /// `portal.go:313-356` at `0dd14c1`); `guild` is `None` for a direct
    /// message, which has no `network` section.
    fn discord(guild: Option<&str>, channel: &str) -> Value {
        let mut content = json!({
            "bridgebot": "@discordbot:example.org",
            "creator": "@discordbot:example.org",
            "protocol": {
                "id": "discordgo",
                "displayname": "Discord",
                "external_url": "https://discord.com/",
            },
            "channel": { "id": channel, "displayname": "general" },
        });
        if let Some(guild) = guild {
            content["network"] = json!({ "id": guild, "displayname": "Example guild" });
        }
        content
    }

    #[test]
    fn parse_bridge_reads_display_names_the_bot_and_the_channel() {
        let content = json!({
            "bridgebot": "@discordbot:example.org",
            "protocol": { "id": "discord", "displayname": "Discord" },
            "network": { "id": "123", "displayname": "myserver" },
            "channel": { "id": "456", "displayname": "general" },
        });
        assert_eq!(
            parse_bridge(&content),
            Bridge {
                bot: Some(owned_user_id!("@discordbot:example.org")),
                channels: vec![channel("discord", Some("123"), "456")],
                ..info(Some("myserver"), Some("Discord"))
            }
        );
    }

    #[test]
    fn a_discord_channel_s_two_bridge_events_give_one_channel() {
        let content = discord(Some(GUILD), GENERAL);
        let events = [(M_BRIDGE, &content), (HALF_SHOT_BRIDGE, &content)];
        assert_eq!(
            room_bridge(events.into_iter()).unwrap().channels,
            [channel("discordgo", Some(GUILD), GENERAL)]
        );
        // A direct message has no network.
        let content = discord(None, GENERAL);
        let events = [(M_BRIDGE, &content), (HALF_SHOT_BRIDGE, &content)];
        assert_eq!(
            room_bridge(events.into_iter()).unwrap().channels,
            [channel("discordgo", None, GENERAL)]
        );
    }

    #[test]
    fn a_channel_needs_a_protocol_id_and_a_channel_id() {
        let has_none = |content: Value| parse_bridge(&content).channels.is_empty();
        let mut blank_channel = discord(Some(GUILD), " ");
        assert!(has_none(blank_channel.clone()));
        blank_channel["channel"] = json!({ "displayname": "general" });
        assert!(has_none(blank_channel));
        let mut no_protocol = discord(Some(GUILD), GENERAL);
        no_protocol["protocol"] = json!({ "displayname": "Discord" });
        assert!(has_none(no_protocol));
        let mut numeric = discord(Some(GUILD), GENERAL);
        numeric["channel"]["id"] = json!(81_384_788_765_712_385_u64);
        assert!(has_none(numeric));
        // Sections that are not objects.
        let mut string_channel = discord(Some(GUILD), GENERAL);
        string_channel["channel"] = json!("456");
        assert!(has_none(string_channel));
        let mut array_protocol = discord(Some(GUILD), GENERAL);
        array_protocol["protocol"] = json!([]);
        assert!(has_none(array_protocol));
        // A blank or missing network ID leaves the channel without one.
        let mut blank_network = discord(Some(""), GENERAL);
        assert_eq!(
            parse_bridge(&blank_network).channels,
            [channel("discordgo", None, GENERAL)]
        );
        blank_network["network"] = json!({ "displayname": "Example guild" });
        assert_eq!(
            parse_bridge(&blank_network).channels,
            [channel("discordgo", None, GENERAL)]
        );
        blank_network["network"] = json!("Example guild");
        assert_eq!(
            parse_bridge(&blank_network).channels,
            [channel("discordgo", None, GENERAL)]
        );
    }

    #[test]
    fn different_channels_are_all_kept_m_bridge_s_first() {
        let other = "81384788765712386";
        let m_bridge = discord(Some(GUILD), GENERAL);
        let half_shot = discord(Some(GUILD), other);
        let events = [
            (HALF_SHOT_BRIDGE, &half_shot),
            (M_BRIDGE, &m_bridge),
            (HALF_SHOT_BRIDGE, &m_bridge),
        ];
        assert_eq!(
            room_bridge(events.into_iter()).unwrap().channels,
            [
                channel("discordgo", Some(GUILD), GENERAL),
                channel("discordgo", Some(GUILD), other),
            ]
        );
    }

    #[test]
    fn parse_bridge_without_network() {
        let content = json!({ "protocol": { "id": "discord", "displayname": "Discord" } });
        assert_eq!(parse_bridge(&content), info(None, Some("Discord")));
    }

    #[test]
    fn parse_bridge_without_display_names_or_a_valid_bot() {
        let content = json!({
            "bridgebot": "discordbot",
            "protocol": { "id": "telegram" },
            "network": { "id": "123", "displayname": 7 },
        });
        assert_eq!(parse_bridge(&content), info(None, None));
    }

    #[test]
    fn parse_bridge_of_non_object_content() {
        assert_eq!(parse_bridge(&json!("m.bridge")), info(None, None));
        assert_eq!(parse_bridge(&json!(null)), info(None, None));
        assert_eq!(
            parse_bridge(&json!({ "network": "myserver" })),
            info(None, None)
        );
    }

    #[test]
    fn parse_bridge_reads_the_room_type_v2_before_the_first_version() {
        let room_type = |content| parse_bridge(&content).room_type;
        // mautrix-discord: a group direct message.
        assert_eq!(
            room_type(
                json!({ "com.beeper.room_type": "dm", "com.beeper.room_type.v2": "group_dm" })
            ),
            Some(RoomType::GroupDm)
        );
        assert_eq!(
            room_type(json!({ "com.beeper.room_type": "dm" })),
            Some(RoomType::Dm)
        );
        assert_eq!(
            room_type(json!({ "com.beeper.room_type.v2": "space" })),
            Some(RoomType::Other)
        );
        // A blank or non-string v2 type counts as missing.
        assert_eq!(
            room_type(json!({ "com.beeper.room_type.v2": " ", "com.beeper.room_type": "dm" })),
            Some(RoomType::Dm)
        );
        assert_eq!(room_type(json!({ "com.beeper.room_type.v2": 1 })), None);
        // Guild channels declare none.
        assert_eq!(
            room_type(json!({ "network": { "displayname": "myserver" } })),
            None
        );
    }

    #[test]
    fn room_bridge_prefers_m_bridge_and_ignores_emptied_state() {
        let half_shot = json!({
            "bridgebot": "@halfshotbot:example.org",
            "network": { "displayname": "half-shot network" },
            "com.beeper.room_type": "dm",
        });
        let m_bridge = json!({
            "bridgebot": "@discordbot:example.org",
            "protocol": { "displayname": "Discord" },
            "com.beeper.room_type.v2": "group_dm",
        });
        let removed = json!({});
        let events = [
            (HALF_SHOT_BRIDGE, &half_shot),
            (M_BRIDGE, &removed),
            (M_BRIDGE, &m_bridge),
        ];
        assert_eq!(
            room_bridge(events.into_iter()),
            Some(Bridge {
                bot: Some(owned_user_id!("@discordbot:example.org")),
                room_type: Some(RoomType::GroupDm),
                ..info(Some("half-shot network"), Some("Discord"))
            })
        );
        let m_bridge_network = json!({ "network": { "displayname": "myserver" } });
        let events = [
            (HALF_SHOT_BRIDGE, &half_shot),
            (M_BRIDGE, &m_bridge_network),
        ];
        assert_eq!(
            room_bridge(events.into_iter()),
            Some(Bridge {
                bot: Some(owned_user_id!("@halfshotbot:example.org")),
                room_type: Some(RoomType::Dm),
                ..info(Some("myserver"), None)
            })
        );
        assert_eq!(room_bridge([(M_BRIDGE, &removed)].into_iter()), None);
    }
}
