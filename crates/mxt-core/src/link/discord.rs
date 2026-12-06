//! Discord message links (design, "Discord message links" in "Files and
//! images"): the one place where mxt relies on one bridge's behaviour,
//! mautrix-discord's, as read at its `main`, `0dd14c1`. Everything here
//! holds only as long as mautrix-discord behaves so.
//!
//! - The room: mautrix-discord's `getBridgeInfo` (`portal.go:313-356`)
//!   writes `protocol.id = "discordgo"`, `channel.id` the portal's Discord
//!   channel and `network.id` its guild, and no network for a direct or
//!   group message, in `m.bridge` and `uk.half-shot.bridge` alike. Discord's
//!   channel IDs are snowflakes, unique across Discord, so the protocol and
//!   the channel name the room. The network only breaks ties: the bridgev2
//!   rewrite of mautrix-discord writes `*<guild>` there (design, "Risks").
//!   A Discord thread is bridged into its parent channel's room, so no room
//!   has a thread's channel ID and links into threads find no room.
//! - The message: no Matrix event names the Discord message ID, but
//!   `handleDiscordMessageCreate` sends each part of a message with the
//!   snowflake's time as the timestamp that the application service API
//!   massages into `origin_server_ts` (`portal.go:662, 686`; backfill alike,
//!   `backfill.go:204-214`), so the message is found by that time
//!   ([`DiscordMessage::time`]).

use crate::ids::Timestamp;
use crate::room::BridgedChannel;

/// The `protocol.id` of mautrix-discord's bridge state.
pub const PROTOCOL: &str = "discordgo";

/// Discord's epoch, 2015-01-01 00:00:00 UTC, in Unix milliseconds: a
/// snowflake's time is `(id >> 22) + EPOCH_MS` (discordgo's
/// `SnowflakeTimestamp`, Discord's documentation, "Snowflakes").
const EPOCH_MS: u64 = 1_420_070_400_000;

/// The hosts of Discord's web app, matched in any case.
const HOSTS: [&str; 6] = [
    "discord.com",
    "ptb.discord.com",
    "canary.discord.com",
    "discordapp.com",
    "ptb.discordapp.com",
    "canary.discordapp.com",
];

/// What a direct or group message has in place of a guild.
const NO_GUILD: &str = "@me";

/// The digits of `u64::MAX`.
const MAX_DIGITS: usize = 20;

/// A link to a Discord message:
/// `https://discord.com/channels/<guild>/<channel>/<message>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscordMessage {
    /// The guild's ID as written, `None` for a direct or group message
    /// (`@me`).
    pub guild: Option<String>,
    /// The channel's ID as written.
    pub channel: String,
    /// The message's ID, a snowflake whose time is [`time`](Self::time).
    pub message: u64,
}

impl DiscordMessage {
    /// `http` or `https`, scheme and host in any case, one of Discord's
    /// hosts, then `/channels/<guild or @me>/<channel>/<message>`, an
    /// optional trailing `/`, and a query or fragment, which is ignored.
    /// Each ID is a snowflake: 1 to 20 ASCII digits that fit in a `u64`. A
    /// link to a channel alone, or with more segments, is no message link.
    pub fn parse(url: &str) -> Option<DiscordMessage> {
        let (scheme, rest) = url.split_once("://")?;
        if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")) {
            return None;
        }
        let rest = rest.find(['?', '#']).map_or(rest, |end| &rest[..end]);
        let (host, path) = rest.split_once('/')?;
        if !HOSTS.iter().any(|known| host.eq_ignore_ascii_case(known)) {
            return None;
        }
        let path = path.strip_suffix('/').unwrap_or(path);
        let mut segments = path.split('/');
        if segments.next()? != "channels" {
            return None;
        }
        let (guild, channel, message) = (segments.next()?, segments.next()?, segments.next()?);
        if segments.next().is_some() {
            return None;
        }
        let guild = if guild == NO_GUILD {
            None
        } else {
            snowflake(guild)?;
            Some(guild.to_owned())
        };
        snowflake(channel)?;
        Some(DiscordMessage {
            guild,
            channel: channel.to_owned(),
            message: snowflake(message)?,
        })
    }

    /// The message's time, which mautrix-discord gives the message's
    /// events as `origin_server_ts`.
    pub fn time(&self) -> Timestamp {
        Timestamp::from_millis((self.message >> 22) + EPOCH_MS)
    }

    /// Whether a room with this bridge state event bridges the link's
    /// channel: the protocol `discordgo` and the same channel, whatever the
    /// network.
    pub fn is_bridged_by(&self, channel: &BridgedChannel) -> bool {
        channel.protocol == PROTOCOL && channel.channel == self.channel
    }

    /// Whether the event's network is the link's guild, both missing for
    /// `@me`; this only breaks ties between rooms that bridge the channel.
    pub fn same_network(&self, channel: &BridgedChannel) -> bool {
        channel.network.as_deref() == self.guild.as_deref()
    }
}

/// A snowflake: 1 to 20 ASCII digits that fit in a `u64`.
fn snowflake(id: &str) -> Option<u64> {
    if id.is_empty() || id.len() > MAX_DIGITS || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    id.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUILD: &str = "81384788765712384";
    const CHANNEL: &str = "290926798999357250";
    const MESSAGE: u64 = 175928847299117063;

    fn in_guild() -> DiscordMessage {
        DiscordMessage {
            guild: Some(GUILD.to_owned()),
            channel: CHANNEL.to_owned(),
            message: MESSAGE,
        }
    }

    fn direct() -> DiscordMessage {
        DiscordMessage {
            guild: None,
            ..in_guild()
        }
    }

    fn bridged(protocol: &str, network: Option<&str>, channel: &str) -> BridgedChannel {
        BridgedChannel {
            protocol: protocol.to_owned(),
            network: network.map(str::to_owned),
            channel: channel.to_owned(),
        }
    }

    #[test]
    fn parse_reads_a_message_link_on_each_host_scheme_and_case() {
        for url in [
            "https://discord.com/channels/81384788765712384/290926798999357250/175928847299117063",
            "https://discordapp.com/channels/81384788765712384/290926798999357250/175928847299117063",
            "https://ptb.discord.com/channels/81384788765712384/290926798999357250/175928847299117063",
            "https://canary.discord.com/channels/81384788765712384/290926798999357250/175928847299117063",
            "https://ptb.discordapp.com/channels/81384788765712384/290926798999357250/175928847299117063",
            "https://canary.discordapp.com/channels/81384788765712384/290926798999357250/175928847299117063",
            "HTTPS://Discord.com/channels/81384788765712384/290926798999357250/175928847299117063",
            "http://discord.com/channels/81384788765712384/290926798999357250/175928847299117063",
            "https://discord.com/channels/81384788765712384/290926798999357250/175928847299117063/",
            "https://discord.com/channels/81384788765712384/290926798999357250/175928847299117063?foo",
            "https://discord.com/channels/81384788765712384/290926798999357250/175928847299117063#bar",
            "https://discord.com/channels/81384788765712384/290926798999357250/175928847299117063/?foo#bar",
        ] {
            assert_eq!(DiscordMessage::parse(url), Some(in_guild()), "{url}");
        }
    }

    #[test]
    fn parse_reads_a_direct_message_link_without_a_guild() {
        assert_eq!(
            DiscordMessage::parse(
                "https://discord.com/channels/@me/290926798999357250/175928847299117063"
            ),
            Some(direct())
        );
    }

    #[test]
    fn parse_does_not_read_channels_other_paths_bad_ids_or_other_hosts() {
        for url in [
            "https://discord.com/channels/81384788765712384/290926798999357250",
            "https://discord.com/channels/81384788765712384/290926798999357250/",
            "https://discord.com/channels/81384788765712384/290926798999357250/175928847299117063/1",
            "https://discord.com/channels/81384788765712384/290926798999357250//",
            "https://discord.com/Channels/81384788765712384/290926798999357250/175928847299117063",
            "https://discord.com/channels/81384788765712384/290926798999357250/abc",
            "https://discord.com/channels/81384788765712384/290926798999357250/1e5",
            "https://discord.com/channels/81384788765712384/290926798999357250/+5",
            "https://discord.com/channels/81384788765712384/abc/175928847299117063",
            "https://discord.com/channels/abc/290926798999357250/175928847299117063",
            "https://discord.com/channels/@ME/290926798999357250/175928847299117063",
            "https://discord.com/channels/81384788765712384/290926798999357250/100000000000000000000",
            "https://discord.com/channels/81384788765712384/290926798999357250/18446744073709551616",
            "https://discord.com/channels/81384788765712384/290926798999357250/000000000000000000001",
            "https://discord.gg/channels/81384788765712384/290926798999357250/175928847299117063",
            "https://www.discord.com/channels/81384788765712384/290926798999357250/175928847299117063",
            "https://discord.com.example.org/channels/81384788765712384/290926798999357250/175928847299117063",
            "https://discord.com:443/channels/81384788765712384/290926798999357250/175928847299117063",
            "https://x.com/channels/81384788765712384/290926798999357250/175928847299117063",
            "ftp://discord.com/channels/81384788765712384/290926798999357250/175928847299117063",
            "discord.com/channels/81384788765712384/290926798999357250/175928847299117063",
            "https://discord.com?/channels/81384788765712384/290926798999357250/175928847299117063",
        ] {
            assert_eq!(DiscordMessage::parse(url), None, "{url}");
        }
    }

    #[test]
    fn parse_reads_ids_up_to_u64_max() {
        let url = "https://discord.com/channels/@me/290926798999357250/18446744073709551615";
        assert_eq!(
            DiscordMessage::parse(url).map(|message| message.message),
            Some(u64::MAX)
        );
    }

    #[test]
    fn time_is_the_snowflakes_time() {
        let at = |message| {
            DiscordMessage {
                message,
                ..in_guild()
            }
            .time()
        };
        // Discord's documented example: 2016-04-30 11:18:25.796 UTC.
        assert_eq!(
            at(175928847299117063),
            Timestamp::from_millis(1462015105796)
        );
        assert_eq!(at(0), Timestamp::from_millis(1420070400000));
        assert_eq!(at(1 << 22), Timestamp::from_millis(1420070400001));
    }

    #[test]
    fn is_bridged_by_needs_the_protocol_and_the_channel_whatever_the_network() {
        let guild_star = format!("*{GUILD}");
        for network in [Some(GUILD), Some(guild_star.as_str()), None] {
            let channel = bridged(PROTOCOL, network, CHANNEL);
            assert!(in_guild().is_bridged_by(&channel), "{network:?}");
        }
        assert!(direct().is_bridged_by(&bridged(PROTOCOL, None, CHANNEL)));
        assert!(direct().is_bridged_by(&bridged(PROTOCOL, Some(GUILD), CHANNEL)));
        assert!(!in_guild().is_bridged_by(&bridged("discord", Some(GUILD), CHANNEL)));
        assert!(!in_guild().is_bridged_by(&bridged(PROTOCOL, Some(GUILD), GUILD)));
    }

    #[test]
    fn same_network_is_the_guild_or_none_for_direct_messages() {
        let guild_star = format!("*{GUILD}");
        assert!(in_guild().same_network(&bridged(PROTOCOL, Some(GUILD), CHANNEL)));
        assert!(!in_guild().same_network(&bridged(PROTOCOL, Some(&guild_star), CHANNEL)));
        assert!(!in_guild().same_network(&bridged(PROTOCOL, Some("1"), CHANNEL)));
        assert!(!in_guild().same_network(&bridged(PROTOCOL, None, CHANNEL)));
        assert!(direct().same_network(&bridged(PROTOCOL, None, CHANNEL)));
        assert!(!direct().same_network(&bridged(PROTOCOL, Some(GUILD), CHANNEL)));
    }
}
