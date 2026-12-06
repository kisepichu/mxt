//! Links that `message.open` reads in the core, with no request, before
//! anything goes to `files.opener` (design, "Links" in "Files and images"):
//! matrix.to links and `matrix:` URIs to rooms, users and messages, and
//! links to Discord messages (`discord`).
//!
//! The Matrix rules follow ruma's parsers, which the adapter runs on the
//! same link (`MatrixToUri::parse` and `MatrixUri::parse`, with
//! `MatrixId::parse_with_sigil` and `parse_with_type`, ruma-common 0.20.2
//! `identifiers/matrix_uri.rs`), so that the core never reads a link as
//! naming other identifiers than ruma does. `MatrixUri::parse` first hands
//! the link to the url crate, which removes tabs and newlines anywhere,
//! trims spaces and control characters at both ends and resolves `.` and
//! `..` segments in `matrix:/…`. The core does not mirror that: it refuses
//! ASCII whitespace and control characters in decoded identifiers, and `.`
//! and `..` as `matrix:` identifiers, so it reads no Matrix link whose
//! identifiers the url crate would change. The core checks identifiers by
//! their sigils and a `:` where `:join` asks for one, and `via` servers for
//! being non-empty, not as ruma validates them: a link the core reads and
//! ruma does not fails in the adapter, and one ruma would read and the core
//! does not goes to `files.opener` (design, "Risks").
//!
//! Every link the core reads as a Matrix link must also be one ruma parses
//! without panicking, because `FindRoom` hands the URL to ruma in the
//! adapter: ruma-common 0.20.2 `MatrixId::parse_with_sigil` indexes the
//! first byte of each side of the `/`, so an empty side panics it, as in
//! `https://matrix.to/#///!room:example.org`. That is why exactly one `/`
//! is dropped at each end and empty segments are refused.

pub mod discord;

use crate::ids::{EventId, RoomId, UserId};
use discord::DiscordMessage;

/// What a matrix.to link starts with, exactly.
pub(crate) const MATRIX_TO: &str = "https://matrix.to/#/";
/// What a Matrix URI starts with, in any case.
const MATRIX_SCHEME: &str = "matrix:";

/// `url` after its `matrix:` scheme, written in any case; `None` when it
/// does not start with one.
pub(crate) fn strip_matrix_scheme(url: &str) -> Option<&str> {
    let scheme = url.get(..MATRIX_SCHEME.len())?;
    scheme
        .eq_ignore_ascii_case(MATRIX_SCHEME)
        .then(|| &url[MATRIX_SCHEME.len()..])
}

/// A link as `message.open` reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// A matrix.to link or a `matrix:` URI to a room, a user or a message.
    Matrix(MatrixLink),
    /// A link to a Discord message.
    Discord(DiscordMessage),
    /// Any other link, for `files.opener`.
    Other,
}

impl Link {
    /// A Matrix link, else a Discord message link, else `Other`.
    pub fn parse(url: &str) -> Link {
        if let Some(link) = matrix_to(url).or_else(|| matrix_uri(url)) {
            Link::Matrix(link)
        } else if let Some(message) = DiscordMessage::parse(url) {
            Link::Discord(message)
        } else {
            Link::Other
        }
    }
}

/// What a Matrix link names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatrixLink {
    /// A room, and a message in it when the link names one.
    Room {
        room: RoomRef,
        event: Option<EventId>,
    },
    /// A user.
    User(UserId),
}

/// A room as a link names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomRef {
    /// A room ID: `!` and text.
    Id(RoomId),
    /// A room alias: `#` and text with a `:`.
    Alias(String),
}

impl RoomRef {
    /// The room ID or the alias.
    pub fn as_str(&self) -> &str {
        match self {
            RoomRef::Id(id) => id.as_str(),
            RoomRef::Alias(alias) => alias,
        }
    }
}

/// `https://matrix.to/#/` and an identifier with its sigil, or a room's and
/// an event's in either order, then optionally `?via=<server>` parameters
/// (ruma's `MatrixToUri::parse`). A trailing `/` of the link, and a leading
/// and a trailing `/` of the identifiers, are dropped as ruma drops them.
fn matrix_to(url: &str) -> Option<MatrixLink> {
    let rest = url.strip_prefix(MATRIX_TO)?;
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let path = path_before_query(rest, false)?;
    let mut segments = trim_slashes(path).split('/');
    let first = decode(segments.next()?)?;
    let second = match segments.next() {
        Some(segment) => Some(decode(segment)?),
        None => None,
    };
    if segments.next().is_some() {
        return None;
    }
    identify(first, second)
}

/// `matrix:` in any case and no authority, then a type and an identifier
/// without its sigil, or a room's pair and an event's in either order, then
/// optionally `via` parameters and one `action`; a fragment is ignored
/// (ruma's `MatrixUri::parse` and `MatrixId::parse_with_type`). A leading
/// and a trailing `/` of the path are dropped as ruma drops them.
fn matrix_uri(url: &str) -> Option<MatrixLink> {
    let rest = strip_matrix_scheme(url)?;
    if rest.starts_with("//") {
        return None;
    }
    let rest = rest.split_once('#').map_or(rest, |(before, _)| before);
    let path = path_before_query(rest, true)?;
    let mut segments = trim_slashes(path).split('/');
    let first = typed(segments.next()?, segments.next()?)?;
    let second = match segments.next() {
        Some(kind) => Some(typed(kind, segments.next()?)?),
        None => None,
    };
    if segments.next().is_some() {
        return None;
    }
    identify(first, second)
}

/// The path before the query, when the query holds only `via=<server>`
/// pairs, each server non-empty, and, with `action`, at most one `action`.
/// Empty pairs are skipped, as ruma's `form_urlencoded` skips them. A second
/// `?` makes no Matrix link.
fn path_before_query(rest: &str, action: bool) -> Option<&str> {
    let Some((path, query)) = rest.split_once('?') else {
        return Some(rest);
    };
    if query.contains('?') {
        return None;
    }
    let mut actions = 0;
    let reads = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .all(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            match key {
                "via" => !value.is_empty(),
                "action" if action => {
                    actions += 1;
                    actions == 1
                }
                _ => false,
            }
        });
    reads.then_some(path)
}

/// Without one leading and one trailing `/`.
fn trim_slashes(path: &str) -> &str {
    let path = path.strip_prefix('/').unwrap_or(path);
    path.strip_suffix('/').unwrap_or(path)
}

/// The identifier of a `matrix:` pair, decoded, with the sigil its type
/// stands for; not `.` or `..`, which the url crate resolves as dot
/// segments before ruma reads the path.
fn typed(kind: &str, id: &str) -> Option<String> {
    let sigil = match kind {
        "u" | "user" => '@',
        "r" | "room" => '#',
        "roomid" => '!',
        "e" | "event" => '$',
        _ => return None,
    };
    let mut id = decode(id)?;
    if matches!(id.as_str(), "." | "..") {
        return None;
    }
    id.insert(0, sigil);
    Some(id)
}

/// A user or a room, or a room and an event in either order, by their
/// sigils (ruma's `MatrixId::parse_with_sigil`).
fn identify(first: String, second: Option<String>) -> Option<MatrixLink> {
    let Some(second) = second else {
        return if first.starts_with('@') {
            user_id(first).map(MatrixLink::User)
        } else {
            room_ref(first).map(|room| MatrixLink::Room { room, event: None })
        };
    };
    let (room, event) = if first.starts_with('$') {
        (second, first)
    } else {
        (first, second)
    };
    Some(MatrixLink::Room {
        room: room_ref(room)?,
        event: Some(event_id(event)?),
    })
}

/// `@` and text with a `:`.
fn user_id(id: String) -> Option<UserId> {
    id.strip_prefix('@')
        .is_some_and(|rest| rest.contains(':'))
        .then(|| UserId::new(id))
}

/// A room ID, `!` and text, or an alias, `#` and text with a `:`.
fn room_ref(id: String) -> Option<RoomRef> {
    if id.strip_prefix('!').is_some_and(|rest| !rest.is_empty()) {
        Some(RoomRef::Id(RoomId::new(id)))
    } else if id.strip_prefix('#').is_some_and(|rest| rest.contains(':')) {
        Some(RoomRef::Alias(id))
    } else {
        None
    }
}

/// `$` and text.
fn event_id(id: String) -> Option<EventId> {
    id.strip_prefix('$')
        .is_some_and(|rest| !rest.is_empty())
        .then(|| EventId::new(id))
}

/// A path segment, decoded on its own (so an encoded `/` stays in it), not
/// empty and without ASCII whitespace or control characters.
fn decode(segment: &str) -> Option<String> {
    if segment.is_empty() {
        return None;
    }
    percent_decode(segment)
        .filter(|id| !id.contains(|c: char| c.is_ascii_whitespace() || c.is_control()))
}

/// `%` and two hex digits to a byte, anything else as is; `None` for a
/// broken `%` sequence or bytes that are not UTF-8.
fn percent_decode(segment: &str) -> Option<String> {
    if !segment.contains('%') {
        return Some(segment.to_owned());
    }
    let mut bytes = Vec::with_capacity(segment.len());
    let mut rest = segment.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        if byte == b'%' {
            let (hex, tail) = tail.split_at_checked(2)?;
            bytes.push(hex_digit(hex[0])? << 4 | hex_digit(hex[1])?);
            rest = tail;
        } else {
            bytes.push(byte);
            rest = tail;
        }
    }
    String::from_utf8(bytes).ok()
}

fn hex_digit(byte: u8) -> Option<u8> {
    char::from(byte)
        .to_digit(16)
        .and_then(|digit| u8::try_from(digit).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room_link(id: &str) -> Link {
        Link::Matrix(MatrixLink::Room {
            room: RoomRef::Id(RoomId::new(id)),
            event: None,
        })
    }

    fn alias_link(alias: &str) -> Link {
        Link::Matrix(MatrixLink::Room {
            room: RoomRef::Alias(alias.to_owned()),
            event: None,
        })
    }

    fn event_link(room: RoomRef, event: &str) -> Link {
        Link::Matrix(MatrixLink::Room {
            room,
            event: Some(EventId::new(event)),
        })
    }

    fn user_link(id: &str) -> Link {
        Link::Matrix(MatrixLink::User(UserId::new(id)))
    }

    fn room_id(id: &str) -> RoomRef {
        RoomRef::Id(RoomId::new(id))
    }

    #[test]
    fn matrix_to_reads_a_room_id_an_alias_and_a_user_encoded_or_not() {
        for url in [
            "https://matrix.to/#/!room:example.org",
            "https://matrix.to/#/%21room%3Aexample.org",
            "https://matrix.to/#/!room%3Aexample.org",
        ] {
            assert_eq!(Link::parse(url), room_link("!room:example.org"), "{url}");
        }
        for url in [
            "https://matrix.to/#/#mxt:example.org",
            "https://matrix.to/#/%23mxt%3Aexample.org",
        ] {
            assert_eq!(Link::parse(url), alias_link("#mxt:example.org"), "{url}");
        }
        for url in [
            "https://matrix.to/#/@alice:example.org",
            "https://matrix.to/#/%40alice%3Aexample.org",
        ] {
            assert_eq!(Link::parse(url), user_link("@alice:example.org"), "{url}");
        }
    }

    #[test]
    fn matrix_to_reads_a_room_and_its_event_in_either_order_with_via() {
        for url in [
            "https://matrix.to/#/!room:example.org/$event:example.org",
            "https://matrix.to/#/!room:example.org/%24event%3Aexample.org",
            "https://matrix.to/#/$event:example.org/!room:example.org",
            "https://matrix.to/#/!room:example.org/$event:example.org?via=example.org&via=other.org",
        ] {
            assert_eq!(
                Link::parse(url),
                event_link(room_id("!room:example.org"), "$event:example.org"),
                "{url}"
            );
        }
        assert_eq!(
            Link::parse("https://matrix.to/#/#mxt:example.org/$event:example.org"),
            event_link(
                RoomRef::Alias("#mxt:example.org".to_owned()),
                "$event:example.org"
            )
        );
    }

    #[test]
    fn matrix_to_keeps_an_encoded_slash_in_its_event_id() {
        assert_eq!(
            Link::parse("https://matrix.to/#/!room:example.org/$abc%2Fdef"),
            event_link(room_id("!room:example.org"), "$abc/def")
        );
    }

    #[test]
    fn matrix_to_drops_a_trailing_slash() {
        assert_eq!(
            Link::parse("https://matrix.to/#/!room:example.org/"),
            room_link("!room:example.org")
        );
        assert_eq!(
            Link::parse("https://matrix.to/#/!room:example.org/?via=example.org"),
            room_link("!room:example.org")
        );
    }

    #[test]
    fn matrix_to_does_not_read_other_parameters_lone_events_or_broken_segments() {
        for url in [
            "https://matrix.to/#/!room:example.org?action=join",
            "https://matrix.to/#/!room:example.org?via=example.org&action=join",
            "https://matrix.to/#/!room:example.org?via=a?via=b",
            "https://matrix.to/#/!room:example.org?via=",
            "https://matrix.to/#/!room:example.org?via",
            "https://matrix.to/#/$event:example.org",
            "https://matrix.to/#/+group:example.org",
            "https://matrix.to/#/#mxt",
            "https://matrix.to/#/@alice",
            "https://matrix.to/#/!",
            "https://matrix.to/#/!room:example.org//$event:example.org",
            "https://matrix.to/#/!room:example.org/$event:example.org/$other:example.org",
            "https://matrix.to/#/!room:example.org/!other:example.org",
            "https://matrix.to/#/@alice:example.org/$event:example.org",
            "https://matrix.to/#/!room%ZZ:example.org",
            "https://matrix.to/#/!room%2:example.org",
            "https://matrix.to/#/!room%FF:example.org",
            "http://matrix.to/#/!room:example.org",
            "https://matrix.to/!room:example.org",
            "https://matrix.to/#/",
            // ruma-common 0.20.2 panics on an empty side of the `/`.
            "https://matrix.to/#///!room:example.org",
            "https://matrix.to/#/!room:example.org//?via=example.org",
        ] {
            assert_eq!(Link::parse(url), Link::Other, "{url}");
        }
    }

    #[test]
    fn matrix_uri_reads_each_type_under_both_names() {
        assert_eq!(
            Link::parse("matrix:roomid/room:example.org"),
            room_link("!room:example.org")
        );
        for url in ["matrix:r/mxt:example.org", "matrix:room/mxt:example.org"] {
            assert_eq!(Link::parse(url), alias_link("#mxt:example.org"), "{url}");
        }
        for url in [
            "matrix:u/alice:example.org",
            "matrix:user/alice:example.org",
        ] {
            assert_eq!(Link::parse(url), user_link("@alice:example.org"), "{url}");
        }
    }

    #[test]
    fn matrix_uri_reads_an_event_after_or_before_a_room_id_or_an_alias() {
        for url in [
            "matrix:roomid/room:example.org/e/event:example.org",
            "matrix:roomid/room:example.org/event/event:example.org",
            "matrix:e/event:example.org/roomid/room:example.org",
        ] {
            assert_eq!(
                Link::parse(url),
                event_link(room_id("!room:example.org"), "$event:example.org"),
                "{url}"
            );
        }
        assert_eq!(
            Link::parse("matrix:r/mxt:example.org/event/event:example.org"),
            event_link(
                RoomRef::Alias("#mxt:example.org".to_owned()),
                "$event:example.org"
            )
        );
    }

    #[test]
    fn matrix_uri_reads_any_case_encoding_via_action_and_a_fragment() {
        for url in [
            "MATRIX:r/mxt:example.org",
            "Matrix:r/mxt:example.org",
            "matrix:r/mxt%3Aexample.org",
            "matrix:/r/mxt:example.org",
            "matrix:r/mxt:example.org/",
            "matrix:r/mxt:example.org?via=example.org",
            "matrix:r/mxt:example.org?action=join",
            "matrix:r/mxt:example.org?via=example.org&via=other.org&action=join",
            "matrix:r/mxt:example.org#fragment",
        ] {
            assert_eq!(Link::parse(url), alias_link("#mxt:example.org"), "{url}");
        }
        assert_eq!(
            Link::parse("matrix:roomid/room:example.org/e/abc%2Fdef"),
            event_link(room_id("!room:example.org"), "$abc/def")
        );
    }

    #[test]
    fn matrix_uri_does_not_read_unknown_types_lone_events_or_an_authority() {
        for url in [
            "matrix:e/event:example.org",
            "matrix:x/y",
            "matrix:R/mxt:example.org",
            "matrix:r/",
            "matrix:r",
            "matrix:",
            "matrix:r/mxt",
            "matrix:u/alice",
            "matrix:roomid/",
            "matrix:r/mxt:example.org/e",
            "matrix:r/mxt:example.org/e/",
            "matrix:r/mxt:example.org/e/event:example.org/e/other:example.org",
            "matrix:u/alice:example.org/e/event:example.org",
            "matrix:r/mxt:example.org/r/other:example.org",
            "matrix://example.org/r/mxt:example.org",
            "matrix:r/mxt:example.org?foo=bar",
            "matrix:r/mxt:example.org?via=",
            "matrix:r/mxt:example.org?action=join&action=chat",
            "matrix:r/mxt%FF:example.org",
            "matrixx:r/mxt:example.org",
        ] {
            assert_eq!(Link::parse(url), Link::Other, "{url}");
        }
    }

    #[test]
    fn matrix_uri_does_not_read_dot_segments_as_identifiers() {
        for url in [
            "matrix:/e/../roomid/x:y",
            "matrix:/roomid/x:y/e/..",
            "matrix:/roomid/x:y/e/.",
            "matrix:/roomid/x:y/e/%2e%2E",
            "matrix:/roomid/x:y/e/.%2e",
            "matrix:roomid/x:y/e/..",
            "matrix:roomid/%2E",
        ] {
            assert_eq!(Link::parse(url), Link::Other, "{url}");
        }
    }

    #[test]
    fn identifiers_with_ascii_whitespace_or_control_characters_are_not_read() {
        for url in [
            "matrix:roomid/room:example.org/e/ev\tent",
            "matrix:roomid/room:example.org/e/ev%09ent",
            "matrix:r/mxt:example.org ",
            "matrix:r/mxt:exa\nmple.org",
            "matrix:u/alice%20:example.org",
            "matrix:roomid/room:example.org%0D",
            "matrix:roomid/room%00:example.org",
            "matrix:roomid/room%7F:example.org",
            "https://matrix.to/#/!room:example.org ",
            "https://matrix.to/#/!room:example.org/$ev%09ent",
            "https://matrix.to/#/@alice%20:example.org",
            "https://matrix.to/#/!room%0A:example.org",
            "https://matrix.to/#/!room:example.org/$event%C2%85",
        ] {
            assert_eq!(Link::parse(url), Link::Other, "{url:?}");
        }
    }

    #[test]
    fn a_discord_message_link_is_a_discord_link_and_anything_else_is_other() {
        assert_eq!(
            Link::parse(
                "https://discord.com/channels/81384788765712384/290926798999357250/175928847299117063"
            ),
            Link::Discord(DiscordMessage {
                guild: Some("81384788765712384".to_owned()),
                channel: "290926798999357250".to_owned(),
                message: 175928847299117063,
            })
        );
        for url in ["https://example.org/", "mailto:alice@example.org", ""] {
            assert_eq!(Link::parse(url), Link::Other, "{url}");
        }
    }

    #[test]
    fn percent_decode_turns_sequences_into_utf8_and_refuses_broken_ones() {
        assert_eq!(percent_decode("a%3Ab%3ac").as_deref(), Some("a:b:c"));
        assert_eq!(percent_decode("%E3%81%82").as_deref(), Some("あ"));
        assert_eq!(percent_decode("plain").as_deref(), Some("plain"));
        assert_eq!(percent_decode("%"), None);
        assert_eq!(percent_decode("%4"), None);
        assert_eq!(percent_decode("%+F"), None);
        assert_eq!(percent_decode("%E3%81"), None);
    }
}
