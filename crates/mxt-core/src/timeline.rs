//! The open room's timeline as plain data: entries, their items and content,
//! and the diffs the matrix adapter forwards from the SDK.

use std::borrow::Cow;
use std::fmt;
use std::num::NonZeroU32;
use std::sync::Arc;

use crate::ids::{EventId, Timestamp, TxnId, UserId};
use crate::rich::RichText;

/// The bytes of an image or file, routed from the matrix adapter to the tui
/// adapter (design, "Functional core"). The core never decodes them, and
/// clones share them.
#[derive(Clone, PartialEq, Eq)]
pub struct MediaBytes(Arc<[u8]>);

impl MediaBytes {
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl From<Vec<u8>> for MediaBytes {
    fn from(bytes: Vec<u8>) -> MediaBytes {
        MediaBytes(bytes.into())
    }
}

/// Only the length: media can be megabytes, which would bury the rest of a
/// message or effect in its debug output and in test failures.
impl fmt::Debug for MediaBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MediaBytes({} bytes)", self.0.len())
    }
}

/// A timeline item: a local echo before the server assigns an event ID, or a
/// remote event. Mirrors the SDK's `TimelineEventItemId`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ItemRef {
    Local(TxnId),
    Remote(EventId),
}

/// A timeline preview (design, "Several previews per item" in "Images in
/// the timeline"): one of an item's images that the timeline shows under
/// it. The tui adapter's wanted lists and cache, the core's queue, the
/// fetches and their answers name each preview by it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PreviewRef {
    pub item: ItemRef,
    pub part: PreviewPart,
}

/// Which of an item's images a [`PreviewRef`] names.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PreviewPart {
    /// An image message's or a sticker's own image.
    Media,
    /// The image of the item's link preview at `index` in
    /// [`TimelineItem::link_previews`], `image` its `mxc://` URI
    /// ([`LinkImage::url`]): an edit that changes the preview's image
    /// changes the key, so the old image never shows for the new one.
    Link { index: usize, image: String },
}

/// The send state of a local echo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendState {
    Sending,
    Sent,
    Failed { error: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyPreview {
    pub event: EventId,
    /// `None` while the replied-to event is not available.
    pub sender_name: Option<String>,
    pub body: Option<String>,
}

/// The reactions with one key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReactionGroup {
    pub key: String,
    /// Who reacted, oldest reaction first (design, "Reactions" in "Matrix
    /// adapter"), the user among them.
    pub senders: Vec<ReactionSender>,
    /// Whether the user is among the senders.
    pub mine: bool,
}

/// What the key of an image reaction starts with (design, "Image
/// reactions"): MSC4027 lets a reaction's key be the `mxc://` URI of an
/// image, which bridges send for custom emoji (mautrix-slack and
/// mautrix-discord) and for every LINE reaction (beeper/line).
const IMAGE_KEY: &str = "mxc://";

impl ReactionGroup {
    /// How many reacted with the key: the number of senders, so the count
    /// the timeline shows and the list of who reacted always agree.
    pub fn count(&self) -> usize {
        self.senders.len()
    }

    /// The key when it is the `mxc://` URI of an image (design, "Image
    /// reactions").
    pub fn image(&self) -> Option<&str> {
        self.key.starts_with(IMAGE_KEY).then_some(self.key.as_str())
    }

    /// What the key shows as at `place` under the message, counted from 1
    /// as `message.react`'s `index` counts: `[image <place>]` for an image
    /// reaction, whose URI says nothing to a reader, otherwise the key.
    pub fn label(&self, place: usize) -> Cow<'_, str> {
        match self.image() {
            Some(_) => Cow::Owned(format!("[image {place}]")),
            None => Cow::Borrowed(&self.key),
        }
    }
}

/// One sender of a reaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReactionSender {
    pub user: UserId,
    /// The display name of the sender's member event in the SDK's store;
    /// `None` without one, or with an empty one. The matrix adapter looks
    /// up no name for the user's own reactions.
    pub name: Option<String>,
}

/// The summary of the thread an item is the root of (design, "Threads"):
/// how many replies it has, which leaves out the root, and the latest
/// reply's time while the SDK has that reply loaded. A thread whose replies
/// are all gone has no summary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadSummary {
    pub replies: NonZeroU32,
    pub latest: Option<Timestamp>,
}

impl ThreadSummary {
    /// Whether the latest reply is newer than `read_up_to`; never without
    /// its time.
    pub fn unread_after(&self, read_up_to: Timestamp) -> bool {
        self.latest.is_some_and(|latest| latest > read_up_to)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MessageContent {
    Text {
        /// The event's plain `body`, without a reply fallback. For messages
        /// mxt sent, it is the Markdown the user typed; `message.edit` loads
        /// it.
        body: String,
        /// The formatted body, or `body` as plain text without one.
        rich: RichText,
    },
    Notice(RichText),
    Emote(RichText),
    Image {
        name: String,
        size: Option<u64>,
        dimensions: Option<(u32, u32)>,
    },
    /// Also video and audio.
    File {
        name: String,
        size: Option<u64>,
        mime: Option<String>,
    },
    /// `dimensions` from the sticker's info, for its preview in the
    /// timeline.
    Sticker {
        body: String,
        dimensions: Option<(u32, u32)>,
    },
    Redacted,
    Undecryptable,
    Unsupported {
        kind: String,
    },
}

impl MessageContent {
    /// Searchable and yankable text: the rich text's plain form (what the
    /// timeline shows, not a text message's Markdown `body`), the file or
    /// image name, the sticker body; `(deleted)`, `(unable to decrypt)`,
    /// `(unsupported: <kind>)` for the others.
    pub fn plain_text(&self) -> String {
        match self {
            MessageContent::Text { rich, .. }
            | MessageContent::Notice(rich)
            | MessageContent::Emote(rich) => rich.to_plain(),
            MessageContent::Image { name, .. } | MessageContent::File { name, .. } => name.clone(),
            MessageContent::Sticker { body, .. } => body.clone(),
            MessageContent::Redacted => "(deleted)".into(),
            MessageContent::Undecryptable => "(unable to decrypt)".into(),
            MessageContent::Unsupported { kind } => format!("(unsupported: {kind})"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineItem {
    pub id: ItemRef,
    pub sender: UserId,
    pub sender_name: String,
    pub timestamp: Timestamp,
    pub content: MessageContent,
    pub reply: Option<ReplyPreview>,
    /// One group per key, in the SDK's order. Read them through
    /// [`TimelineItem::shown_reactions`].
    pub reactions: Vec<ReactionGroup>,
    pub edited: bool,
    /// `Some` for local echoes.
    pub send_state: Option<SendState>,
    /// `Some` for the root of a thread. No item of the main timeline is a
    /// reply in a thread: the SDK leaves them out of it.
    pub thread_summary: Option<ThreadSummary>,
    /// The link previews the message carries, in its order (design, "Link
    /// previews" in "Matrix adapter"): empty for an item without them, for
    /// every item that is no `m.room.message` event, and for every item
    /// while `ui.timeline.link_previews` is `"off"`.
    pub link_previews: Vec<LinkPreview>,
}

impl TimelineItem {
    /// The reactions in the order the timeline shows them under the
    /// message, the user's own among them: the SDK's order. The single
    /// source of that order: the timeline draws them in it, and the emoji
    /// picker lists them first in it.
    pub fn shown_reactions(&self) -> &[ReactionGroup] {
        &self.reactions
    }

    /// The image reactions among [`TimelineItem::shown_reactions`], each
    /// with its label at its place (see [`ReactionGroup::label`]), in that
    /// order.
    pub fn reaction_images(&self) -> impl Iterator<Item = ReactionImage> + '_ {
        self.shown_reactions()
            .iter()
            .enumerate()
            .filter_map(|(index, group)| {
                let url = group.image()?.to_owned();
                let label = group.label(index + 1).into_owned();
                Some(ReactionImage { label, url })
            })
    }
}

/// An image reaction of a message (design, "Image reactions"): its label,
/// `[image <place>]`, and its key, the image's `mxc://` URI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReactionImage {
    pub label: String,
    pub url: String,
}

/// A link preview that a message carries, as the sender's client or bridge
/// put it in the event (design, "Link previews" in "Matrix adapter"): mxt
/// never fetches a linked page and never asks the homeserver for a preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkPreview {
    /// The URL in the message that the preview is for (its matched URL).
    pub url: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub image: Option<LinkImage>,
}

/// A link preview's image in the homeserver's media repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkImage {
    /// The image's `mxc://` URI.
    pub url: String,
    /// The image's width and height, when the preview gives both.
    pub dimensions: Option<(u32, u32)>,
}

impl LinkPreview {
    /// The host of [`LinkPreview::url`] as written (design, "Link previews"
    /// in "Timeline"): after an `http://` or `https://` scheme in any case,
    /// the text up to the first `/`, `\`, `?` or `#`, after its last `@`,
    /// without a `:port`, so `https://user@www.example.org:8443/a` gives
    /// `www.example.org`. A `\` ends the host as browsers end it for these
    /// two schemes: `https://evil.example\@good.example/` gives
    /// `evil.example`, the host a browser opens. A host in brackets (an IPv6
    /// address) keeps them and loses only a port after them. An empty host,
    /// a `[` without its `]`, a `]` followed by anything but nothing or a
    /// `:port`, or a URL of another scheme or without one, gives the whole
    /// URL.
    pub fn host(&self) -> &str {
        let url = self.url.as_str();
        let Some(rest) = ["http://", "https://"].into_iter().find_map(|scheme| {
            url.get(..scheme.len())
                .filter(|start| start.eq_ignore_ascii_case(scheme))
                .map(|_| &url[scheme.len()..])
        }) else {
            return url;
        };
        let authority = rest
            .find(['/', '\\', '?', '#'])
            .map_or(rest, |end| &rest[..end]);
        let host_port = authority
            .rsplit_once('@')
            .map_or(authority, |(_, host_port)| host_port);
        let host = if host_port.starts_with('[') {
            host_port
                .find(']')
                .filter(|&end| matches!(host_port.as_bytes().get(end + 1), None | Some(b':')))
                .map_or("", |end| &host_port[..=end])
        } else {
            host_port
                .find(':')
                .map_or(host_port, |port| &host_port[..port])
        };
        if host.is_empty() { url } else { host }
    }

    /// The preview's text in the message view (design, "Link previews in
    /// the message view"): its title, its description and its URL, one per
    /// line, a missing title or description left out, without a trailing
    /// line break. The title and the URL go through [`one_line`]; the
    /// description keeps its `\n`s and has each other control character
    /// and each U+2028 and U+2029 as a space.
    pub fn view_text(&self) -> String {
        // Each replacement is a one-byte space for a character of at least
        // one byte, so the text is never longer than its parts: one
        // allocation.
        let mut text = String::with_capacity(
            self.title.as_ref().map_or(0, |title| title.len() + 1)
                + self
                    .description
                    .as_ref()
                    .map_or(0, |description| description.len() + 1)
                + self.url.len(),
        );
        if let Some(title) = &self.title {
            text.extend(spaced(title, breaks_one_line));
            text.push('\n');
        }
        if let Some(description) = &self.description {
            text.extend(spaced(description, |c| c != '\n' && breaks_one_line(c)));
            text.push('\n');
        }
        text.extend(spaced(&self.url, breaks_one_line));
        text
    }
}

/// `text` on one line: each control character (`\n`, `\r`, `\t` and the
/// rest) and each U+2028 and U+2029 written as a space, borrowed when it
/// has none. For text that must not split its line, such as the names in
/// the message view's reaction lines and a link preview's title.
pub fn one_line(text: &str) -> Cow<'_, str> {
    if text.contains(breaks_one_line) {
        // Never longer than `text`: each replacement is a one-byte space.
        let mut owned = String::with_capacity(text.len());
        owned.extend(spaced(text, breaks_one_line));
        Cow::Owned(owned)
    } else {
        Cow::Borrowed(text)
    }
}

/// Whether [`one_line`] writes `c` as a space.
fn breaks_one_line(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}

/// The characters of `text`, each one that `space` picks as a space.
fn spaced(text: &str, space: impl Fn(char) -> bool) -> impl Iterator<Item = char> {
    text.chars().map(move |c| if space(c) { ' ' } else { c })
}

/// One entry of the timeline, in the SDK's order (oldest first).
#[derive(Clone, Debug, PartialEq, Eq)]
// Most entries are items, so boxing them would cost an allocation per item
// and save little memory.
#[allow(clippy::large_enum_variant)]
pub enum TimelineEntry {
    Item(TimelineItem),
    /// Start of a day; the timestamp of the first item of that day.
    DateDivider(Timestamp),
    ReadMarker,
    /// Anything the first release does not show (state events, membership
    /// changes). Kept so indices match the SDK's.
    Hidden,
}

/// Mirrors eyeball-im's `VectorDiff`, so the adapter can forward SDK diffs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineDiff {
    Append(Vec<TimelineEntry>),
    Clear,
    PushFront(TimelineEntry),
    PushBack(TimelineEntry),
    PopFront,
    PopBack,
    Insert(usize, TimelineEntry),
    Set(usize, TimelineEntry),
    Remove(usize),
    Truncate(usize),
    Reset(Vec<TimelineEntry>),
}

/// Applies one diff. Out-of-range indices are ignored (and are a bug in the
/// sender), never a panic.
pub fn apply_diff(entries: &mut Vec<TimelineEntry>, diff: TimelineDiff) {
    match diff {
        TimelineDiff::Append(new) => entries.extend(new),
        TimelineDiff::Clear => entries.clear(),
        TimelineDiff::PushFront(entry) => entries.insert(0, entry),
        TimelineDiff::PushBack(entry) => entries.push(entry),
        TimelineDiff::PopFront => {
            if !entries.is_empty() {
                entries.remove(0);
            }
        }
        TimelineDiff::PopBack => {
            entries.pop();
        }
        TimelineDiff::Insert(index, entry) => {
            if index <= entries.len() {
                entries.insert(index, entry);
            }
        }
        TimelineDiff::Set(index, entry) => {
            if let Some(slot) = entries.get_mut(index) {
                *slot = entry;
            }
        }
        TimelineDiff::Remove(index) => {
            if index < entries.len() {
                entries.remove(index);
            }
        }
        TimelineDiff::Truncate(len) => entries.truncate(len),
        TimelineDiff::Reset(new) => *entries = new,
    }
}

/// An item sent by the current user (design, "Functional core"). The sender
/// is taken from the item itself, so a caller cannot pass the wrong one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnEvent(ItemRef);

impl OwnEvent {
    pub fn new(item: &TimelineItem, me: &UserId) -> Option<OwnEvent> {
        (item.sender == *me).then(|| OwnEvent(item.id.clone()))
    }

    pub fn item(&self) -> &ItemRef {
        &self.0
    }
}

/// What the composer's text becomes when it is sent (design, "Functional
/// core"). Replying and editing at the same time, editing another user's
/// message, and replying to a local echo (which has no event ID to reply to)
/// cannot be expressed.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Draft {
    #[default]
    New,
    Reply {
        to: EventId,
    },
    Edit {
        target: OwnEvent,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: ItemRef, sender: &str) -> TimelineItem {
        TimelineItem {
            id,
            sender: UserId::new(sender),
            sender_name: sender.into(),
            timestamp: Timestamp::from_millis(0),
            content: MessageContent::Text {
                body: "hi".into(),
                rich: RichText::plain("hi"),
            },
            reply: None,
            reactions: Vec::new(),
            edited: false,
            send_state: None,
            thread_summary: None,
            link_previews: Vec::new(),
        }
    }
    /// Distinct entries, told apart by `n`.
    fn entries(ns: &[u64]) -> Vec<TimelineEntry> {
        ns.iter()
            .map(|&n| TimelineEntry::DateDivider(Timestamp::from_millis(n)))
            .collect()
    }
    fn applied(start: &[u64], diff: TimelineDiff) -> Vec<TimelineEntry> {
        let mut entries = entries(start);
        apply_diff(&mut entries, diff);
        entries
    }
    fn entry(n: u64) -> TimelineEntry {
        TimelineEntry::DateDivider(Timestamp::from_millis(n))
    }

    #[test]
    fn plain_text_of_each_content_variant() {
        let cases = [
            (
                MessageContent::Text {
                    body: "a\nb".into(),
                    rich: RichText::plain("a\nb"),
                },
                "a\nb",
            ),
            // The rendered text, not the Markdown source.
            (
                MessageContent::Text {
                    body: "**bold**".into(),
                    rich: RichText::plain("bold"),
                },
                "bold",
            ),
            (MessageContent::Notice(RichText::plain("notice")), "notice"),
            (MessageContent::Emote(RichText::plain("waves")), "waves"),
            (
                MessageContent::Image {
                    name: "cat.png".into(),
                    size: Some(1024),
                    dimensions: Some((640, 480)),
                },
                "cat.png",
            ),
            (
                MessageContent::File {
                    name: "notes.pdf".into(),
                    size: None,
                    mime: Some("application/pdf".into()),
                },
                "notes.pdf",
            ),
            (
                MessageContent::Sticker {
                    body: "a happy cat".into(),
                    dimensions: Some((512, 512)),
                },
                "a happy cat",
            ),
            (MessageContent::Redacted, "(deleted)"),
            (MessageContent::Undecryptable, "(unable to decrypt)"),
            (
                MessageContent::Unsupported {
                    kind: "m.poll.start".into(),
                },
                "(unsupported: m.poll.start)",
            ),
        ];
        for (content, plain) in cases {
            assert_eq!(content.plain_text(), plain, "{content:?}");
        }
    }

    #[test]
    fn apply_diff_for_every_variant() {
        use TimelineDiff::*;
        let cases = [
            (Append(entries(&[3, 4])), &[1, 2, 3, 4][..]),
            (Clear, &[]),
            (PushFront(entry(0)), &[0, 1, 2]),
            (PushBack(entry(3)), &[1, 2, 3]),
            (PopFront, &[2]),
            (PopBack, &[1]),
            (Insert(1, entry(9)), &[1, 9, 2]),
            (Insert(2, entry(9)), &[1, 2, 9]),
            (Set(1, entry(9)), &[1, 9]),
            (Remove(0), &[2]),
            (Truncate(1), &[1]),
            (Truncate(5), &[1, 2]),
            (Reset(entries(&[7])), &[7]),
        ];
        for (diff, expected) in cases {
            let label = format!("{diff:?}");
            assert_eq!(applied(&[1, 2], diff), entries(expected), "{label}");
        }
    }

    #[test]
    fn apply_diff_ignores_out_of_range_indices() {
        use TimelineDiff::*;
        for diff in [Insert(3, entry(9)), Set(2, entry(9)), Remove(2)] {
            let label = format!("{diff:?}");
            assert_eq!(applied(&[1, 2], diff), entries(&[1, 2]), "{label}");
        }
        for diff in [PopFront, PopBack, Set(0, entry(9)), Remove(0)] {
            let label = format!("{diff:?}");
            assert_eq!(applied(&[], diff), entries(&[]), "{label}");
        }
    }

    #[test]
    fn own_event_only_for_the_users_own_items() {
        let me = UserId::new("@alice:example.org");
        let local = ItemRef::Local(TxnId::new("txn1"));
        let remote = ItemRef::Remote(EventId::new("$event1:example.org"));
        for id in [local, remote] {
            let own = OwnEvent::new(&item(id.clone(), "@alice:example.org"), &me);
            assert_eq!(own.as_ref().map(OwnEvent::item), Some(&id));
            assert_eq!(OwnEvent::new(&item(id, "@bob:example.org"), &me), None);
        }
    }

    #[test]
    fn a_thread_is_unread_after_a_time_only_with_a_newer_latest_reply() {
        let summary = |latest: Option<u64>| ThreadSummary {
            replies: NonZeroU32::new(3).unwrap(),
            latest: latest.map(Timestamp::from_millis),
        };
        let read_up_to = Timestamp::from_millis(2_000);
        assert!(summary(Some(2_001)).unread_after(read_up_to));
        assert!(!summary(Some(2_000)).unread_after(read_up_to));
        assert!(!summary(Some(1_999)).unread_after(read_up_to));
        assert!(!summary(None).unread_after(read_up_to));
    }

    #[test]
    fn media_bytes_debug_shows_the_length_but_not_the_bytes() {
        let bytes = MediaBytes::from(b"secret".to_vec());
        assert_eq!(format!("{bytes:?}"), "MediaBytes(6 bytes)");
        assert_eq!(bytes.as_bytes(), b"secret");
    }

    fn preview(url: &str) -> LinkPreview {
        LinkPreview {
            url: url.into(),
            title: None,
            description: None,
            image: None,
        }
    }

    #[test]
    fn a_link_previews_host() {
        let cases = [
            ("https://user@www.example.org:8443/a?b#c", "www.example.org"),
            // The userinfo ends at the last `@`, and its `:` is no port.
            ("https://user:p@ss@www.example.org:8443/", "www.example.org"),
            ("HTTP://Example.org", "Example.org"),
            ("https://example.org?x", "example.org"),
            ("https://example.org#x", "example.org"),
            // A browser ends the host at the `\` and opens `evil.example`.
            ("https://evil.example\\@good.example/", "evil.example"),
            ("https://[2001:db8::1]:8443/", "[2001:db8::1]"),
            ("https://[2001:db8::1]/a", "[2001:db8::1]"),
        ];
        for (url, host) in cases {
            assert_eq!(preview(url).host(), host, "{url}");
        }
        for url in [
            "https:///a",
            "https://[2001:db8::1/",
            // Browsers reject text after the `]` that is not a `:port`.
            "https://[2001:db8::1]evil/",
            "mailto:a@example.org",
            "example.org",
        ] {
            assert_eq!(preview(url).host(), url, "{url}");
        }
    }

    #[test]
    fn a_link_previews_view_text() {
        let full = LinkPreview {
            title: Some("Title".into()),
            description: Some("Description".into()),
            ..preview("https://example.org/a")
        };
        assert_eq!(
            full.view_text(),
            "Title\nDescription\nhttps://example.org/a"
        );
        let untitled = LinkPreview {
            title: None,
            ..full.clone()
        };
        assert_eq!(untitled.view_text(), "Description\nhttps://example.org/a");
        let undescribed = LinkPreview {
            description: None,
            ..full
        };
        assert_eq!(undescribed.view_text(), "Title\nhttps://example.org/a");
        assert_eq!(
            preview("https://example.org/a").view_text(),
            "https://example.org/a"
        );
    }

    #[test]
    fn a_link_previews_view_text_keeps_line_breaks_only_in_the_description() {
        let messy = LinkPreview {
            title: Some("A\tlong\u{2028}title".into()),
            description: Some("one\ntwo\rthree\u{2029}four".into()),
            ..preview("https://example.org/a\nb")
        };
        assert_eq!(
            messy.view_text(),
            "A long title\none\ntwo three four\nhttps://example.org/a b"
        );
    }

    #[test]
    fn one_line_borrows_plain_text_and_spaces_line_breaks() {
        assert!(matches!(
            one_line("plain text"),
            Cow::Borrowed("plain text")
        ));
        assert_eq!(one_line("a\nb\r\tc\u{2028}d\u{2029}e"), "a b  c d e");
    }
}
