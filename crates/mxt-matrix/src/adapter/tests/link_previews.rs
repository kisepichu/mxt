//! Link previews against the mock homeserver (design, "Link previews" in
//! "Matrix adapter"): the items of messages that carry them, image and file
//! messages among them, as the room opens and as edits and redactions
//! change them, none for a sticker or with `ui.timeline.link_previews =
//! "off"`, and `FetchPreview` of a link preview's image.

use matrix_sdk::ruma::{
    events::{AnySyncTimelineEvent, room::EncryptedFile},
    serde::Raw,
};
use mxt_core::timeline::{LinkImage, LinkPreview, PreviewPart, PreviewRef};
use serde_json::{Value, json};

use super::previews::{DOWNLOAD, THUMBNAIL, TOO_LARGE, naming};
use super::*;

const BOB: &str = "@bob:example.org";
const URL: &str = "https://www.example.org/a";
const IMAGE: &str = "mxc://example.org/image";

/// The event `$<name>` of type `kind` from Bob with `content`, as JSON.
fn event(name: &str, kind: &str, content: Value) -> Raw<AnySyncTimelineEvent> {
    let event = json!({
        "type": kind,
        "event_id": format!("${name}:example.org"),
        "sender": BOB,
        "origin_server_ts": 1_000,
        "content": content,
    });
    Raw::new(&event).unwrap().cast_unchecked()
}

/// The message `$<name>` of `msgtype` with the body `body` and `previews`
/// as mautrix-discord sends them, under `com.beeper.linkpreviews`.
fn message(name: &str, msgtype: &str, body: &str, previews: Value) -> Raw<AnySyncTimelineEvent> {
    let content = json!({
        "msgtype": msgtype,
        "body": body,
        "com.beeper.linkpreviews": previews,
    });
    event(name, "m.room.message", content)
}

/// The edit `$<name>` of `$<of>` from Bob with `new_content`, as
/// mautrix-discord bridges the embeds Discord adds to a message
/// (`portal.go:809-958` at `0dd14c1`).
fn edit(name: &str, of: &str, new_content: Value) -> Raw<AnySyncTimelineEvent> {
    let body = format!("* {}", new_content["body"].as_str().unwrap());
    let content = json!({
        "msgtype": new_content["msgtype"],
        "body": body,
        "m.new_content": new_content,
        "m.relates_to": { "rel_type": "m.replace", "event_id": format!("${of}:example.org") },
    });
    event(name, "m.room.message", content)
}

/// mautrix-discord's entry of a link embed with its image in an
/// unencrypted portal (`portal_convert.go:562-598` at `0dd14c1`).
fn embed() -> Value {
    json!({
        "matched_url": URL,
        "og:title": "A title",
        "og:description": "A description",
        "og:image": IMAGE,
        "og:image:width": 640,
        "og:image:height": 480,
        "og:image:type": "image/png",
        "matrix:image:size": 4096,
    })
}

/// `embed` with `file`, the encrypted image of an encrypted portal, in
/// place of `og:image`, and `size` as its size.
fn encrypted_embed(file: &EncryptedFile, size: u64) -> Value {
    let mut entry = embed();
    let fields = entry.as_object_mut().unwrap();
    fields.remove("og:image");
    fields.insert(
        "beeper:image:encryption".to_owned(),
        serde_json::to_value(file).unwrap(),
    );
    fields.insert("matrix:image:size".to_owned(), json!(size));
    entry
}

/// The preview of `embed`, its image at `image`.
fn embedded(image: &str) -> LinkPreview {
    LinkPreview {
        url: URL.to_owned(),
        title: Some("A title".to_owned()),
        description: Some("A description".to_owned()),
        image: Some(LinkImage {
            url: image.to_owned(),
            dimensions: Some((640, 480)),
        }),
    }
}

/// The image `image` of the link preview at `index` of `item`.
fn link(item: &ItemRef, index: usize, image: &str) -> PreviewRef {
    PreviewRef {
        item: item.clone(),
        part: PreviewPart::Link {
            index,
            image: image.to_owned(),
        },
    }
}

fn previews_of(adapter: &Adapter, message: &ItemRef) -> Vec<LinkPreview> {
    let item = item(&adapter.core.entries, message).expect("the message");
    item.link_previews.clone()
}

/// `event` synced into `ROOM`.
async fn sync(adapter: &Adapter, event: impl Into<Raw<AnySyncTimelineEvent>>) {
    let room_id = ruma::RoomId::parse(ROOM).unwrap();
    let joined = JoinedRoomBuilder::new(&room_id).add_timeline_event(event);
    adapter.server.sync_room(&adapter.client, joined).await;
}

/// Applies the diffs until `message` is edited as `done` says.
async fn until_edited(
    adapter: &mut Adapter,
    message: &ItemRef,
    done: impl Fn(&TimelineItem) -> bool,
) {
    adapter
        .core
        .until("the edit", |entries| {
            item(entries, message).is_some_and(|item| item.edited && done(item))
        })
        .await;
}

#[tokio::test]
async fn messages_carry_their_link_previews_when_the_room_opens_and_as_they_arrive() {
    let mut adapter = Adapter::without_rooms().await;
    let room_id = ruma::RoomId::parse(ROOM).unwrap();
    let text = message("text", "m.text", URL, json!([embed()]));
    let joined = JoinedRoomBuilder::new(&room_id).add_timeline_event(text);
    adapter.server.sync_room(&adapter.client, joined).await;
    adapter.effect(MatrixEffect::SubscribeTimeline(room()));
    let text = ItemRef::Remote(EventId::new("$text:example.org"));
    adapter
        .core
        .until("the message", |entries| item(entries, &text).is_some())
        .await;
    assert_eq!(previews_of(&adapter, &text), vec![embedded(IMAGE)]);

    let notice = message("notice", "m.notice", URL, json!([embed()]));
    let notice = adapter.sync_event("notice", notice).await;
    assert_eq!(previews_of(&adapter, &notice), vec![embedded(IMAGE)]);
}

#[tokio::test]
async fn a_sticker_carries_none() {
    let mut adapter = Adapter::start().await;
    let content = json!({
        "body": "a happy cat",
        "info": { "w": 256, "h": 256, "mimetype": "image/png" },
        "url": "mxc://example.org/sticker",
        "com.beeper.linkpreviews": [embed()],
    });
    let sticker = event("sticker", "m.sticker", content);
    let sticker = adapter.sync_event("sticker", sticker).await;
    let item = item(&adapter.core.entries, &sticker).unwrap();
    assert!(matches!(item.content, MessageContent::Sticker { .. }));
    assert_eq!(item.link_previews, vec![]);
}

/// The design reads the previews of every `m.room.message`, whatever its
/// `msgtype` (MSC4095 allows them on every one): an image item lays out its
/// own image and then its link previews'.
#[tokio::test]
async fn image_and_file_messages_carry_their_link_previews() {
    let mut adapter = Adapter::start().await;
    let content = json!({
        "msgtype": "m.image",
        "body": "cat.png",
        "info": { "w": 256, "h": 256, "mimetype": "image/png", "size": 2048 },
        "url": "mxc://example.org/cat",
        "com.beeper.linkpreviews": [embed()],
    });
    let image = event("image", "m.room.message", content);
    let image = adapter.sync_event("image", image).await;
    let shown = item(&adapter.core.entries, &image).unwrap();
    assert!(matches!(shown.content, MessageContent::Image { .. }));
    assert_eq!(shown.link_previews, vec![embedded(IMAGE)]);

    let content = json!({
        "msgtype": "m.file",
        "body": "notes.txt",
        "info": { "mimetype": "text/plain", "size": 5 },
        "url": "mxc://example.org/notes",
        "com.beeper.linkpreviews": [embed()],
    });
    let file = event("file", "m.room.message", content);
    let file = adapter.sync_event("file", file).await;
    let shown = item(&adapter.core.entries, &file).unwrap();
    assert!(matches!(shown.content, MessageContent::File { .. }));
    assert_eq!(shown.link_previews, vec![embedded(IMAGE)]);
}

#[tokio::test]
async fn an_edit_brings_link_previews_and_a_later_one_without_them_removes_them() {
    let mut adapter = Adapter::start().await;
    let bridged = message("bridged", "m.text", URL, json!([]));
    let bridged = adapter.sync_event("bridged", bridged).await;
    assert_eq!(previews_of(&adapter, &bridged), vec![]);

    let with = json!({
        "msgtype": "m.text",
        "body": URL,
        "com.beeper.linkpreviews": [embed()],
    });
    sync(&adapter, edit("embeds", "bridged", with)).await;
    until_edited(&mut adapter, &bridged, |_| true).await;
    assert_eq!(previews_of(&adapter, &bridged), vec![embedded(IMAGE)]);

    let body = "https://www.example.org/b";
    let without = json!({ "msgtype": "m.text", "body": body });
    sync(&adapter, edit("again", "bridged", without)).await;
    until_edited(
        &mut adapter,
        &bridged,
        |item| matches!(&item.content, MessageContent::Text { body: text, .. } if text == body),
    )
    .await;
    assert_eq!(previews_of(&adapter, &bridged), vec![]);
}

#[tokio::test]
async fn a_redacted_message_carries_none() {
    let mut adapter = Adapter::start().await;
    let bridged = message("bridged", "m.text", URL, json!([embed()]));
    let bridged = adapter.sync_event("bridged", bridged).await;
    assert_eq!(previews_of(&adapter, &bridged), vec![embedded(IMAGE)]);

    let target = ruma::EventId::parse("$bridged:example.org").unwrap();
    let bob = ruma::UserId::parse(BOB).unwrap();
    let redaction = EventFactory::new()
        .redaction(&target)
        .sender(&bob)
        .event_id(&ruma::EventId::parse("$redaction:example.org").unwrap());
    sync(&adapter, redaction).await;
    adapter
        .core
        .until("the redaction", |entries| {
            item(entries, &bridged).is_some_and(|item| item.content == MessageContent::Redacted)
        })
        .await;
    assert_eq!(previews_of(&adapter, &bridged), vec![]);
}

#[tokio::test]
async fn with_link_previews_off_a_message_carries_none() {
    let mut adapter = Adapter::start_with(PREVIEW_TIMEOUT, false).await;
    let bridged = message("bridged", "m.text", URL, json!([embed()]));
    let bridged = adapter.sync_event("bridged", bridged).await;
    assert_eq!(previews_of(&adapter, &bridged), vec![]);
}

#[tokio::test]
async fn a_plain_link_preview_image_is_the_server_s_thumbnail() {
    let mut adapter = Adapter::start().await;
    adapter.mock_thumbnail(200).await;
    adapter
        .server
        .mock_authed_media_download()
        .ok_image()
        .expect(0)
        .mount()
        .await;
    let bridged = message("bridged", "m.text", URL, json!([embed()]));
    let bridged = adapter.sync_event("bridged", bridged).await;

    let fetched = adapter.fetch_preview(link(&bridged, 0, IMAGE)).await;
    assert_eq!(fetched.as_deref(), Some(&b"binaryjpegthumbnaildata"[..]));
    assert_eq!(naming(&adapter.requests(THUMBNAIL).await, "image"), 1);
}

#[tokio::test]
async fn an_encrypted_link_preview_image_is_its_file_decrypted() {
    let mut adapter = Adapter::start().await;
    let (file, ciphertext) = adapter.encrypted("secret", b"the image").await;
    adapter
        .server
        .mock_authed_media_download()
        .ok_bytes(ciphertext)
        .expect(1)
        .mount()
        .await;
    let entry = encrypted_embed(&file, 4096);
    let bridged = message("bridged", "m.text", URL, json!([entry]));
    let bridged = adapter.sync_event("bridged", bridged).await;
    let image = file.url.to_string();
    assert_eq!(previews_of(&adapter, &bridged), vec![embedded(&image)]);

    let fetched = adapter.fetch_preview(link(&bridged, 0, &image)).await;
    assert_eq!(fetched.as_deref(), Some(&b"the image"[..]));
    assert!(adapter.requests(THUMBNAIL).await.is_empty());
}

#[tokio::test]
async fn a_link_preview_image_above_ten_mib_is_not_fetched() {
    let mut adapter = Adapter::start().await;
    let (file, _) = adapter.encrypted("secret", b"the image").await;
    let entry = encrypted_embed(&file, TOO_LARGE);
    let bridged = message("bridged", "m.text", URL, json!([entry]));
    let bridged = adapter.sync_event("bridged", bridged).await;

    let fetched = adapter
        .fetch_preview(link(&bridged, 0, file.url.as_str()))
        .await;
    assert_eq!(fetched, None);
    assert!(adapter.requests(DOWNLOAD).await.is_empty());
    assert!(adapter.requests(THUMBNAIL).await.is_empty());
}

#[tokio::test]
async fn a_link_preview_image_the_message_does_not_have_answers_preview_failed() {
    let mut adapter = Adapter::start().await;
    // Only the edit's image is asked for.
    adapter.mock_thumbnail(200).await;
    let bridged = message("bridged", "m.text", URL, json!([embed()]));
    let bridged = adapter.sync_event("bridged", bridged).await;
    let other = "mxc://example.org/other";
    assert_eq!(adapter.fetch_preview(link(&bridged, 0, other)).await, None);
    assert_eq!(adapter.fetch_preview(link(&bridged, 1, IMAGE)).await, None);

    // An edit that changes the image: the old one is gone.
    let mut changed = embed();
    changed["og:image"] = json!(other);
    let new_content = json!({
        "msgtype": "m.text",
        "body": URL,
        "com.beeper.linkpreviews": [changed],
    });
    sync(&adapter, edit("changed", "bridged", new_content)).await;
    until_edited(&mut adapter, &bridged, |_| true).await;
    assert_eq!(adapter.fetch_preview(link(&bridged, 0, IMAGE)).await, None);
    let fetched = adapter.fetch_preview(link(&bridged, 0, other)).await;
    assert_eq!(fetched.as_deref(), Some(&b"binaryjpegthumbnaildata"[..]));
    assert!(adapter.requests(DOWNLOAD).await.is_empty());
    let thumbnails = adapter.requests(THUMBNAIL).await;
    assert_eq!(
        (naming(&thumbnails, "image"), naming(&thumbnails, "other")),
        (0, 1)
    );
}
