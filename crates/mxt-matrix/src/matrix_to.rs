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
/// `<a href>` (ruma-html 0.9.0 `AnchorUri::parse`). `matrix:` URIs need no
/// check: `MatrixUri::parse` puts a sigil before each side.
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
