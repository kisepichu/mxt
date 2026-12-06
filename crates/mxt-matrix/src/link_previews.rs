//! The link previews a message carries (design, "Link previews" in "Matrix
//! adapter"), read from the event's raw JSON: MSC4095's `m.url_previews`
//! ("Bundled URL previews", merged into the proposals repository as
//! `840a96c`, in no released specification yet), and its unstable form
//! `com.beeper.linkpreviews`, which mautrix-discord
//! (`portal_convert.go:685-779` at `0dd14c1`) and mautrix-go's bridges
//! write. ruma reads them only with its feature `unstable-msc4095`, for
//! `m.text` alone, and fails a content that has both keys, so they are read
//! here, and nothing else of the content. mxt never fetches a linked page
//! and never asks the homeserver for a preview.

use matrix_sdk::ruma::{
    MxcUri, UInt,
    events::{
        AnySyncTimelineEvent,
        room::{EncryptedFile, ImageInfo, MediaSource},
    },
    serde::Raw,
};
use matrix_sdk_ui::timeline::EventTimelineItem;
use mxt_core::timeline::{LinkImage, LinkPreview};
use serde::Deserialize;
use serde_json::{Map, Value};

/// The keys of a message's content that may hold its previews; serde skips
/// the rest of the content.
#[derive(Deserialize)]
struct Keys {
    /// MSC4095's name.
    #[serde(rename = "m.url_previews")]
    stable: Option<Value>,
    /// MSC4095's unstable prefix, which mautrix bridges write.
    #[serde(rename = "com.beeper.linkpreviews")]
    unstable: Option<Value>,
}

/// An edit's content, of which only the new content counts: it replaces
/// the whole content, previews included.
#[derive(Deserialize)]
struct Edit {
    #[serde(rename = "m.new_content")]
    new_content: Option<Keys>,
}

/// An entry that shows: the entry, its preview, and its image's source for
/// `media::fetch_preview`; [`image_in`] reads the image's info from the
/// entry only for the preview it fetches.
struct Read<'a> {
    entry: &'a Map<String, Value>,
    preview: LinkPreview,
    source: Option<MediaSource>,
}

/// The link previews of `event` that show, in its order; none for a local
/// echo, which has no JSON before its remote echo.
pub(crate) fn link_previews(event: &EventTimelineItem) -> Vec<LinkPreview> {
    previews_in(keys(event.latest_edit_json(), event.original_json()))
}

/// The info and the source of the image of `event`'s link preview at
/// `index` among those [`link_previews`] gives, while that image's
/// `mxc://` URI is `image`; `None` otherwise, as after an edit that changed
/// or removed it. The info has the image's dimensions and size, and no
/// thumbnail, so `media::fetch_preview` asks for a plain image as the
/// server's thumbnail and for an encrypted one as its file.
pub(crate) fn image(
    event: &EventTimelineItem,
    index: usize,
    image: &str,
) -> Option<(ImageInfo, MediaSource)> {
    image_in(
        keys(event.latest_edit_json(), event.original_json()),
        index,
        image,
    )
}

fn previews_in(keys: Option<Keys>) -> Vec<LinkPreview> {
    keys.map_or_else(Vec::new, |keys| {
        reads(&keys).map(|read| read.preview).collect()
    })
}

fn image_in(keys: Option<Keys>, index: usize, image: &str) -> Option<(ImageInfo, MediaSource)> {
    let keys = keys?;
    let read = reads(&keys).nth(index)?;
    let shown = read.preview.image?;
    let source = read.source.filter(|_| shown.url == image)?;
    Some((image_info(read.entry, shown.dimensions), source))
}

/// The preview keys of the content the SDK shows: with `edit`, the JSON of
/// the latest edit it applied, those of the edit's `m.new_content`, which
/// replaces the whole content, so an edit without previews removes them;
/// else those of `original`, the event's JSON (for an encrypted event,
/// both are the decrypted events). A content that does not deserialize has
/// none.
fn keys(
    edit: Option<&Raw<AnySyncTimelineEvent>>,
    original: Option<&Raw<AnySyncTimelineEvent>>,
) -> Option<Keys> {
    match edit {
        Some(edit) => edit.get_field::<Edit>("content").ok()??.new_content,
        None => original?.get_field::<Keys>("content").ok()?,
    }
}

fn reads(keys: &Keys) -> impl Iterator<Item = Read<'_>> {
    entries(keys).iter().filter_map(read)
}

/// The entries: `m.url_previews` when it is an array, even an empty one,
/// which says the sender wants none (it is the accepted name, and a sender
/// that writes both keys means it); otherwise `com.beeper.linkpreviews`
/// when that is an array; otherwise none.
fn entries(keys: &Keys) -> &[Value] {
    [&keys.stable, &keys.unstable]
        .into_iter()
        .find_map(|value| value.as_ref()?.as_array())
        .map_or(&[], Vec::as_slice)
}

/// `entry` when it shows: an object whose matched URL
/// (`matrix:matched_url`, then `matched_url`) is a non-empty string, with a
/// title (`og:title`), a description (`og:description`) or an image (see
/// [`image_source`]). A field of another type counts as absent, and so does
/// a blank title or description. An entry with only its matched URL asks
/// the receiver to fetch the preview, which mxt never does.
fn read(entry: &Value) -> Option<Read<'_>> {
    let entry = entry.as_object()?;
    let url = ["matrix:matched_url", "matched_url"]
        .into_iter()
        .find_map(|key| string(entry, key).filter(|url| !url.is_empty()))?;
    let text = |key: &str| {
        string(entry, key)
            .filter(|text| !text.trim().is_empty())
            .map(str::to_owned)
    };
    let (title, description) = (text("og:title"), text("og:description"));
    let source = image_source(entry);
    if title.is_none() && description.is_none() && source.is_none() {
        return None;
    }
    let image = source.as_ref().map(|source| LinkImage {
        url: match source {
            MediaSource::Plain(uri) => uri.to_string(),
            MediaSource::Encrypted(file) => file.url.to_string(),
        },
        dimensions: dimensions(entry),
    });
    Some(Read {
        entry,
        preview: LinkPreview {
            url: url.to_owned(),
            title,
            description,
            image,
        },
        source,
    })
}

fn string<'a>(entry: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    entry.get(key)?.as_str()
}

/// The entry's image in the homeserver's media repository: the encrypted
/// file (`matrix:image:encrypted`, then `beeper:image:encryption`) when it
/// parses as ruma's `EncryptedFile` with a valid `mxc://` URI, else
/// `og:image` when it is a valid `mxc://` URI. Anything else, an
/// `https://` URL among them, is no image: mxt fetches nothing outside the
/// media repository.
fn image_source(entry: &Map<String, Value>) -> Option<MediaSource> {
    let encrypted = ["matrix:image:encrypted", "beeper:image:encryption"]
        .into_iter()
        .find_map(|key| {
            let file = EncryptedFile::deserialize(entry.get(key)?).ok()?;
            file.url
                .is_valid()
                .then(|| MediaSource::Encrypted(Box::new(file)))
        });
    encrypted.or_else(|| {
        let uri = <&MxcUri>::from(string(entry, "og:image")?);
        uri.is_valid().then(|| MediaSource::Plain(uri.to_owned()))
    })
}

/// `og:image:width` and `og:image:height`, when both are positive integers
/// that fit 32 bits.
fn dimensions(entry: &Map<String, Value>) -> Option<(u32, u32)> {
    let side = |key| {
        let side = u32::try_from(entry.get(key)?.as_u64()?).ok()?;
        (side > 0).then_some(side)
    };
    Some((side("og:image:width")?, side("og:image:height")?))
}

/// The image's info: its `dimensions`, its size from `matrix:image:size`,
/// and no thumbnail.
fn image_info(entry: &Map<String, Value>, dimensions: Option<(u32, u32)>) -> ImageInfo {
    let mut info = ImageInfo::new();
    if let Some((width, height)) = dimensions {
        info.width = Some(width.into());
        info.height = Some(height.into());
    }
    info.size = entry
        .get("matrix:image:size")
        .and_then(Value::as_u64)
        .and_then(UInt::new);
    info
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const URL: &str = "https://www.example.org/a";
    const IMAGE: &str = "mxc://example.org/image";
    const SECRET: &str = "mxc://example.org/secret";

    /// The JSON of an `m.room.message` event with `content`.
    fn event(content: Value) -> Raw<AnySyncTimelineEvent> {
        let event = json!({
            "type": "m.room.message",
            "event_id": "$event:example.org",
            "sender": "@bot:example.org",
            "origin_server_ts": 1,
            "content": content,
        });
        Raw::new(&event).unwrap().cast_unchecked()
    }

    /// A text message's content with `previews` under `key`.
    fn text(key: &str, previews: Value) -> Value {
        let mut content = json!({ "msgtype": "m.text", "body": URL });
        content[key] = previews;
        content
    }

    /// The previews of the message with `content`.
    fn previews(content: Value) -> Vec<LinkPreview> {
        previews_in(keys(None, Some(&event(content))))
    }

    /// The previews of the message with `content` once the SDK applied an
    /// edit with `new_content`.
    fn edited(content: Value, new_content: Value) -> Vec<LinkPreview> {
        let edit = event(json!({
            "msgtype": "m.text",
            "body": "* edited",
            "m.new_content": new_content,
            "m.relates_to": { "rel_type": "m.replace", "event_id": "$event:example.org" },
        }));
        previews_in(keys(Some(&edit), Some(&event(content))))
    }

    fn image_of(content: Value, index: usize, image: &str) -> Option<(ImageInfo, MediaSource)> {
        image_in(keys(None, Some(&event(content))), index, image)
    }

    /// An entry as mautrix-discord writes one for a link embed with an
    /// image in an unencrypted portal (`portal_convert.go:562-598` at
    /// `0dd14c1`).
    fn discord() -> Value {
        json!({
            "matched_url": URL,
            "og:url": URL,
            "og:title": "A title",
            "og:description": "A description",
            "og:image": IMAGE,
            "og:image:width": 640,
            "og:image:height": 480,
            "og:image:type": "image/png",
            "matrix:image:size": 4096,
        })
    }

    fn preview(title: Option<&str>, description: Option<&str>, image: Option<&str>) -> LinkPreview {
        LinkPreview {
            url: URL.to_owned(),
            title: title.map(Into::into),
            description: description.map(Into::into),
            image: image.map(|url| LinkImage {
                url: url.to_owned(),
                dimensions: Some((640, 480)),
            }),
        }
    }

    /// An encrypted file at `url` (ruma-events `room/message/url_preview.rs`'s
    /// tests).
    fn encrypted(url: &str) -> Value {
        json!({
            "hashes": { "sha256": "AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI" },
            "iv": "AQEBAQEBAQEBAQEBAQEBAQ",
            "key": {
                "alg": "A256CTR",
                "ext": true,
                "k": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                "key_ops": ["decrypt", "encrypt"],
                "kty": "oct",
            },
            "v": "v2",
            "url": url,
        })
    }

    #[test]
    fn mautrix_discord_s_entry_gives_its_preview_and_its_plain_image() {
        let content = text("com.beeper.linkpreviews", json!([discord()]));
        assert_eq!(
            previews(content.clone()),
            vec![preview(Some("A title"), Some("A description"), Some(IMAGE))]
        );
        let Some((info, MediaSource::Plain(uri))) = image_of(content, 0, IMAGE) else {
            panic!("no plain image");
        };
        assert_eq!(uri.as_str(), IMAGE);
        let size = |side: u32| Some(UInt::from(side));
        assert_eq!((info.width, info.height), (size(640), size(480)));
        assert_eq!(info.size, size(4096));
        assert!(info.thumbnail_source.is_none());
    }

    #[test]
    fn an_encrypted_image_is_the_image_with_its_file_s_uri() {
        let entry = json!({
            "matched_url": URL,
            "og:title": "A title",
            "og:image:width": 640,
            "og:image:height": 480,
            "beeper:image:encryption": encrypted(SECRET),
        });
        let content = text("com.beeper.linkpreviews", json!([entry]));
        assert_eq!(
            previews(content.clone()),
            vec![preview(Some("A title"), None, Some(SECRET))]
        );
        let Some((_, MediaSource::Encrypted(file))) = image_of(content, 0, SECRET) else {
            panic!("no encrypted image");
        };
        assert_eq!(file.url.as_str(), SECRET);
    }

    #[test]
    fn the_stable_names_in_m_url_previews_are_read_likewise() {
        let entries = json!([
            {
                "matrix:matched_url": URL,
                "og:title": "A title",
                "og:image": IMAGE,
                "og:image:width": 640,
                "og:image:height": 480,
            },
            {
                "matrix:matched_url": URL,
                "og:description": "A description",
                "og:image:width": 640,
                "og:image:height": 480,
                "matrix:image:encrypted": encrypted(SECRET),
            },
        ]);
        let content = text("m.url_previews", entries);
        assert_eq!(
            previews(content.clone()),
            vec![
                preview(Some("A title"), None, Some(IMAGE)),
                preview(None, Some("A description"), Some(SECRET)),
            ]
        );
        assert!(matches!(
            image_of(content, 1, SECRET),
            Some((_, MediaSource::Encrypted(_)))
        ));
    }

    #[test]
    fn m_url_previews_wins_when_it_is_an_array_even_an_empty_one() {
        let mut content = text("com.beeper.linkpreviews", json!([discord()]));
        content["m.url_previews"] = json!([]);
        assert_eq!(previews(content.clone()), vec![]);
        // No array: the unstable key's.
        content["m.url_previews"] = json!({});
        assert_eq!(previews(content).len(), 1);
        // Neither is an array.
        assert_eq!(previews(text("com.beeper.linkpreviews", json!({}))), vec![]);
        assert_eq!(
            previews(json!({ "msgtype": "m.text", "body": URL })),
            vec![]
        );
    }

    #[test]
    fn entries_without_a_matched_url_or_anything_to_show_are_skipped() {
        let entries = json!([
            "https://www.example.org/a",
            { "og:title": "No matched URL" },
            { "matched_url": "", "og:title": "An empty matched URL" },
            { "matched_url": 5, "og:title": "A matched URL that is no string" },
            { "matched_url": URL },
            { "matched_url": URL, "og:title": " ", "og:description": "\n" },
            { "matched_url": URL, "og:title": "Shown" },
        ]);
        assert_eq!(
            previews(text("com.beeper.linkpreviews", entries)),
            vec![preview(Some("Shown"), None, None)]
        );
    }

    #[test]
    fn a_field_of_another_type_counts_as_absent_and_the_rest_stays() {
        let mut entry = discord();
        entry["og:title"] = json!(5);
        entry["og:image:width"] = json!("640");
        let previews = previews(text("com.beeper.linkpreviews", json!([entry])));
        let mut expected = preview(None, Some("A description"), Some(IMAGE));
        if let Some(image) = &mut expected.image {
            image.dimensions = None;
        }
        assert_eq!(previews, vec![expected]);
    }

    #[test]
    fn an_image_outside_the_media_repository_is_no_image() {
        let mut entry = discord();
        entry["og:image"] = json!("https://example.org/a.png");
        let content = text("com.beeper.linkpreviews", json!([entry]));
        assert_eq!(
            previews(content.clone()),
            vec![preview(Some("A title"), Some("A description"), None)]
        );
        assert!(image_of(content, 0, "https://example.org/a.png").is_none());
        // With nothing else to show, the entry is skipped.
        let entry = json!({ "matched_url": URL, "og:image": "https://example.org/a.png" });
        assert_eq!(
            previews(text("com.beeper.linkpreviews", json!([entry]))),
            vec![]
        );
        // An encrypted file whose URI is no `mxc://` URI is none either, and
        // `og:image` is read instead.
        let mut entry = discord();
        entry["beeper:image:encryption"] = encrypted("https://example.org/a.png");
        let content = text("com.beeper.linkpreviews", json!([entry]));
        assert!(matches!(
            image_of(content, 0, IMAGE),
            Some((_, MediaSource::Plain(_)))
        ));
    }

    #[test]
    fn dimensions_need_two_positive_sides_that_fit_32_bits() {
        let dimensions = |width: Value, height: Value| {
            let mut entry = discord();
            entry["og:image:width"] = width;
            entry["og:image:height"] = height;
            let previews = previews(text("com.beeper.linkpreviews", json!([entry])));
            previews[0].image.as_ref().unwrap().dimensions
        };
        assert_eq!(dimensions(json!(640), json!(480)), Some((640, 480)));
        assert_eq!(dimensions(json!(0), json!(480)), None);
        assert_eq!(dimensions(json!(640), json!(-480)), None);
        assert_eq!(dimensions(json!(640), json!(4_294_967_296_u64)), None);
        assert_eq!(dimensions(json!(640), Value::Null), None);
    }

    #[test]
    fn a_size_above_2_53_minus_1_negative_or_a_float_is_no_size() {
        let size = |size: Value| {
            let mut entry = discord();
            entry["matrix:image:size"] = size;
            let content = text("com.beeper.linkpreviews", json!([entry]));
            let (info, _) = image_of(content, 0, IMAGE).expect("the image stays");
            info.size
        };
        assert_eq!(size(json!(9_007_199_254_740_991_u64)), Some(UInt::MAX));
        assert_eq!(size(json!(9_007_199_254_740_992_u64)), None);
        assert_eq!(size(json!(-1)), None);
        assert_eq!(size(json!(4096.0)), None);
        assert_eq!(size(json!(4096.5)), None);
    }

    #[test]
    fn a_malformed_encrypted_file_beside_og_image_gives_the_plain_image() {
        let malformed = |change: fn(&mut Map<String, Value>)| {
            let mut file = encrypted(SECRET);
            change(file.as_object_mut().unwrap());
            file
        };
        let files = [
            malformed(|file| drop(file.remove("key"))),
            malformed(|file| file["key"]["k"] = json!("AAAA")),
            malformed(|file| drop(file.remove("hashes"))),
        ];
        for file in files {
            for key in ["matrix:image:encrypted", "beeper:image:encryption"] {
                let mut entry = discord();
                entry[key] = file.clone();
                let content = text("com.beeper.linkpreviews", json!([entry]));
                assert_eq!(
                    previews(content.clone()),
                    vec![preview(Some("A title"), Some("A description"), Some(IMAGE))],
                    "{key}: {file}"
                );
                assert!(
                    matches!(
                        image_of(content, 0, IMAGE),
                        Some((_, MediaSource::Plain(uri))) if uri.as_str() == IMAGE
                    ),
                    "{key}: {file}"
                );
            }
        }
    }

    #[test]
    fn an_edit_s_new_content_replaces_the_previews() {
        let original = text("com.beeper.linkpreviews", json!([discord()]));
        let mut other = discord();
        other["og:title"] = json!("Another title");
        assert_eq!(
            edited(
                original.clone(),
                text("com.beeper.linkpreviews", json!([other]))
            ),
            vec![preview(
                Some("Another title"),
                Some("A description"),
                Some(IMAGE)
            )]
        );
        // An edit without previews removes them.
        let without = json!({ "msgtype": "m.text", "body": URL });
        assert_eq!(edited(original, without), vec![]);
        // An edit that brings them.
        let plain = json!({ "msgtype": "m.text", "body": URL });
        let with = text("com.beeper.linkpreviews", json!([discord()]));
        assert_eq!(edited(plain, with).len(), 1);
    }

    #[test]
    fn the_image_of_another_index_or_another_uri_is_none() {
        let mut second = discord();
        second["og:image"] = json!("mxc://example.org/second");
        let content = text("com.beeper.linkpreviews", json!([discord(), second]));
        assert!(image_of(content.clone(), 0, IMAGE).is_some());
        assert!(image_of(content.clone(), 1, IMAGE).is_none());
        assert!(image_of(content.clone(), 2, IMAGE).is_none());
        assert!(image_of(content.clone(), 0, "mxc://example.org/second").is_none());
        assert!(image_of(content, 1, "mxc://example.org/second").is_some());
    }
}
