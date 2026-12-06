//! The `matrix.to` links that ruma cannot read without panicking.

/// What a `matrix.to` link starts with, as ruma matches it.
const BASE: &str = "https://matrix.to/#/";

/// Whether ruma reads `uri` without panicking: `false` only for a
/// `matrix.to` link whose identifiers, after the base and before the first
/// `?`, without one `/` at the end of the link and then one `/` at each
/// end, are exactly one `/` with an empty side.
///
/// ruma-common 0.20.2, `src/identifiers/matrix_uri.rs`: `MatrixToUri::parse`
/// strips the base and one `/` at the end (lines 295-296) and passes the
/// part before the first `?` to `MatrixId::parse_with_sigil` (line 302).
/// That strips one `/` at each end (lines 50-51), refuses more than one `/`
/// (line 56), splits at the one left (line 60) and reads the first byte of
/// each side (lines 64, 65 and 68), which panics with "index out of bounds"
/// when the side is empty. Percent-decoding never empties a side. ruma reads
/// the second side only after some first bytes; this refuses an empty side
/// whatever the other is.
///
/// Every call into ruma that reaches `parse_with_sigil` checks its string
/// here first: `MatrixToUri::parse`, and `ElementData::to_matrix` for an
/// `<a href>` (ruma-html 0.9.0 `AnchorUri::parse`); `clippy.toml` refuses
/// both except where an `expect` says that the check comes first. `matrix:`
/// URIs need no check: `MatrixUri::parse` puts a sigil before each side.
pub(crate) fn is_safe(uri: &str) -> bool {
    let Some(rest) = uri.strip_prefix(BASE) else {
        return true;
    };
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let ids = rest.split_once('?').map_or(rest, |(ids, _)| ids);
    let ids = ids.strip_prefix('/').unwrap_or(ids);
    let ids = ids.strip_suffix('/').unwrap_or(ids);
    !ids.split_once('/').is_some_and(|(first, second)| {
        !second.contains('/') && (first.is_empty() || second.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::{MatrixToUri, matrix_uri::MatrixId, owned_room_id, owned_user_id};

    use super::*;

    #[test]
    fn only_an_empty_side_is_unsafe() {
        for (uri, safe) in [
            // ruma reads these, extra slashes and all.
            ("https://matrix.to/#/@alice:example.org//", true),
            ("https://matrix.to/#/!room:example.org//", true),
            (
                "https://matrix.to/#//!room:example.org/$event:example.org/",
                true,
            ),
            // ruma refuses these without panicking: an unknown identifier,
            // none, or more than one `/` between identifiers.
            ("https://matrix.to/#/x//", true),
            ("https://matrix.to/#///", true),
            ("https://matrix.to/#////", true),
            // Not matrix.to links.
            ("https://example.org/#///x", true),
            ("matrix:roomid//e//", true),
            // ruma would panic on these.
            ("https://matrix.to/#///x", false),
            ("https://matrix.to/#/////", false),
            (
                "https://matrix.to/#/!room:example.org//?via=example.org",
                false,
            ),
            ("https://matrix.to/#/!room:example.org///", false),
            ("https://matrix.to/#/$event:example.org///", false),
        ] {
            assert_eq!(is_safe(uri), safe, "{uri}");
        }
    }

    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "each link passes `is_safe` first"
    )]
    fn ruma_reads_the_safe_links_with_extra_slashes() {
        let id = |uri: &str| {
            assert!(is_safe(uri), "{uri}");
            MatrixToUri::parse(uri).unwrap().id().clone()
        };
        assert_eq!(
            id("https://matrix.to/#/@alice:example.org//"),
            MatrixId::User(owned_user_id!("@alice:example.org"))
        );
        assert_eq!(
            id("https://matrix.to/#/!room:example.org//"),
            MatrixId::Room(owned_room_id!("!room:example.org"))
        );
    }
}
