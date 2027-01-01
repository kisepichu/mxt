//! Effects: what `App::update` asks the adapters to do, as plain data.

use std::borrow::{Borrow, BorrowMut};
use std::fmt;
use std::ops::Range;

use crate::action::FocusMode;
use crate::ids::{EventId, RoomId, SendId, TimelineId, TxnId, UserId};
use crate::keys::Key;
use crate::mention::RenderedBody;
use crate::resolver::TimerId;
use crate::room::NotificationMode;
use crate::timeline::{ItemRef, MediaBytes, PreviewRef, ReactionImage};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Executed by the matrix adapter.
    Matrix(MatrixEffect),
    /// Executed by the tui adapter.
    Ui(UiEffect),
    /// Executed by the binary, which owns the files mxt keeps beside the
    /// SDK's stores.
    Store(StoreEffect),
}

/// What the binary writes to its files (design, "Functional core").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreEffect {
    /// Replaces the history file with both histories, each oldest first
    /// (design, "Line editing"). A newer one replaces one still waiting.
    SaveHistory {
        commands: Vec<String>,
        searches: Vec<String>,
    },
}

/// A message to send from the composer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    pub body: RenderedBody,
    pub kind: OutgoingKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutgoingKind {
    New,
    /// A reply needs the replied-to event's ID, so a local echo cannot be
    /// replied to until it is sent.
    Reply {
        to: EventId,
    },
    /// Replaces the content of the user's own `target`.
    Edit {
        target: ItemRef,
    },
}

/// The recovery key (or passphrase) typed in `SECRET` mode, on its way to
/// the matrix adapter. `Debug` shows nothing of it, so effects can be
/// printed, in test failures for example, without it. The line editor edits
/// it in its own buffer while it is typed (design, "Line editing").
#[derive(Clone, PartialEq, Eq)]
pub struct RecoveryKey(String);

impl RecoveryKey {
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Empty or only whitespace: entering it skips recovery.
    pub fn is_blank(&self) -> bool {
        self.0.trim().is_empty()
    }
}

impl Borrow<String> for RecoveryKey {
    fn borrow(&self) -> &String {
        &self.0
    }
}

impl BorrowMut<String> for RecoveryKey {
    fn borrow_mut(&mut self) -> &mut String {
        &mut self.0
    }
}

impl From<String> for RecoveryKey {
    fn from(key: String) -> RecoveryKey {
        RecoveryKey(key)
    }
}

impl fmt::Debug for RecoveryKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RecoveryKey(..)")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatrixEffect {
    SubscribeTimeline(RoomId),
    UnsubscribeTimeline(RoomId),
    /// The thread of `room` whose root is `root`, shown in place of the
    /// room's main timeline: its diffs come as `Msg::Timeline` for the
    /// thread's `TimelineId`. Replaces a thread subscribed before.
    SubscribeThread {
        room: RoomId,
        root: EventId,
    },
    UnsubscribeThread {
        room: RoomId,
        root: EventId,
    },
    /// `room.mark_read`: a receipt for the room's latest event, and clear its
    /// manual unread mark.
    MarkRoomRead(RoomId),
    /// Load older events of the timeline, a room's main timeline or one of
    /// its threads; answered with `Msg::PaginationDone` or
    /// `Msg::PaginationFailed` for it.
    PaginateBackwards(TimelineId),
    /// A receipt of the configured kind and the fully read marker, both on `event`.
    SendReceipt {
        room: RoomId,
        event: EventId,
    },
    /// One receipt of the configured kind on `event`, the newest remote
    /// event of the thread rooted at `root` (design, "Threads"): unthreaded
    /// when `unthreaded` (the main timeline is read and older than `event`),
    /// else threaded with `root` as its `thread_id`. Never both: `/sync`
    /// carries one receipt per user, kind and event, and Synapse keeps the
    /// unthreaded one. The fully read marker stays the main timeline's.
    SendThreadReceipt {
        room: RoomId,
        root: EventId,
        event: EventId,
        unthreaded: bool,
    },
    /// Send through the timeline, a room's main timeline or one of its
    /// threads, which adds the thread relation; answered with
    /// `Msg::SendQueued` once the room's send queue has it, or
    /// `Msg::SendFailed` when it cannot be queued (the timeline is not
    /// open, for example). The local echo shows the send state after that.
    /// An edit of a sent message has no local echo, so it is answered when
    /// it leaves the queue: `SendQueued` once sent, `SendFailed` when
    /// refused.
    Send {
        timeline: TimelineId,
        id: SendId,
        message: Outgoing,
    },
    /// The room's joined members; answered with `Msg::MembersLoaded`.
    LoadMembers(RoomId),
    /// Delete (redact) the user's own item.
    Redact {
        room: RoomId,
        item: ItemRef,
    },
    /// Add the user's reaction with `key`, or remove it if they sent it.
    ToggleReaction {
        room: RoomId,
        item: ItemRef,
        key: String,
    },
    /// Send a failed local echo again.
    Resend {
        room: RoomId,
        txn: TxnId,
    },
    /// Set the room's notification mode to `mode` (design, "Notification
    /// modes"): `Mute`, `AllMessages` and `MentionsAndKeywords` become the
    /// room's own push rule, and `Default` removes the room's rules, so the
    /// account default applies. The changes run in the order they were
    /// sent. The core has set the room's mode already; a change that fails
    /// is answered with `Msg::RoomModeChanged` with the mode the SDK reads,
    /// which a failed change leaves as it was, then `Msg::EffectFailed`.
    SetMode {
        room: RoomId,
        mode: NotificationMode,
    },
    /// Save the item's image or file in the download directory; answered with
    /// `Msg::Downloaded`.
    Download {
        room: RoomId,
        item: ItemRef,
    },
    /// Send the file at `path` as an image or file message into the
    /// timeline, with the thread relation for a thread.
    Upload {
        timeline: TimelineId,
        path: String,
    },
    /// The item's image for the message view, an image message's or a
    /// sticker's; answered with `Msg::ImageFetched` or
    /// `Msg::ImageUnavailable`.
    FetchImage {
        room: RoomId,
        item: ItemRef,
    },
    /// The image of an image reaction for the message view (design, "Image
    /// reactions"): `url`, the reaction's key, an `mxc://` URI; answered
    /// with `Msg::ReactionImageFetched`, and with nothing when it fails,
    /// which the matrix adapter logs at `debug`.
    FetchReactionImage {
        url: String,
    },
    /// The image of `preview` for the timeline (design, "Images in the
    /// timeline"): an image message's or a sticker's own, a thumbnail when
    /// there is one, or the image of one of the item's link previews;
    /// answered with `Msg::PreviewFetched`, or with `Msg::PreviewFailed`
    /// for any failure, never `Msg::EffectFailed`.
    FetchPreview {
        room: RoomId,
        preview: PreviewRef,
    },
    /// Where `event` is (design, "Going to the replied-to message"): from
    /// the room's event cache, else with one request for the event;
    /// answered with `Msg::EventLocated` or `Msg::LocateFailed`, never
    /// `Msg::EffectFailed`.
    LocateEvent {
        room: RoomId,
        event: EventId,
    },
    /// Import the secrets from secret storage with the key, which signs this
    /// device (design, "Startup"); answered with `Msg::Recovered`, or with
    /// `Msg::EffectFailed` for a wrong key or an account without secret
    /// storage.
    Recover(RecoveryKey),
    /// `:join`: join the room `target` names (an alias, a room ID, or a
    /// matrix.to link or a `matrix:` URI to one), which accepts its invite,
    /// or find the direct message with the user it names; answered with
    /// `Msg::Joined`, with `Msg::NoDirectMessage` when no direct message is
    /// found, or with `Msg::EffectFailed`.
    Join {
        target: String,
    },
    /// Create an encrypted direct message with `user`, unless the lookup of
    /// `Join` finds one by now; answered with `Msg::Joined` with the user ID
    /// as the target, or with `Msg::EffectFailed`.
    CreateDm {
        user: UserId,
    },
    /// The room a link names (`target`, the link as written), or the direct
    /// message with the user it names, found without joining or creating
    /// anything (design, "Links that `gx` opens" in "Joining rooms and
    /// direct messages"); answered with `Msg::Joined` with `how` `Already`,
    /// with `Msg::NotJoined` for a room the user is not in or a pending
    /// direct invite, with `Msg::NoDirectMessage`, or with
    /// `Msg::EffectFailed`.
    FindRoom {
        target: String,
    },
    /// `:leave`: leave the room with the SDK's leave (design, "Leaving a
    /// room" in "Matrix adapter"). Nothing answers a success: the room
    /// list's `Msg::RoomRemoved` follows. A failure is `Msg::EffectFailed`.
    Leave {
        room: RoomId,
    },
}

/// What the message view shows. A message's `reactions` are one line per
/// reaction shown under it, in that order, with who reacted (design, "Who
/// reacted"), which the view appends after an empty line; empty for the
/// help views and for a message without reactions. Its
/// `reaction_images` are its image reactions, in the same order, whose
/// images the view draws under their labels once
/// `UiEffect::ShowReactionImage` brings them (design, "Image reactions");
/// empty for the help views.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewContent {
    /// The text for the scratch editor: a message's or a help view's. A
    /// message's has the byte ranges of the search's matches on it while
    /// the highlight is shown (design, "Search and jumps"); a help view's
    /// has none. The matches are in `text`, which comes first, never in the
    /// previews or the reaction lines. `previews` are the texts of the
    /// message's link previews in its order
    /// ([`LinkPreview::view_text`](crate::timeline::LinkPreview::view_text)),
    /// which the view appends each after an empty line, after the text and
    /// before the reaction lines (design, "Link previews in the message
    /// view"): only for a text message, a notice and an emote, empty for
    /// every other message and for the help views.
    Text {
        text: String,
        matches: Vec<Range<usize>>,
        previews: Vec<String>,
        reactions: Vec<String>,
        reaction_images: Vec<ReactionImage>,
    },
    /// An image message or a sticker: its name (a sticker's body), size and
    /// dimensions, which the reaction lines follow, and the image once
    /// `UiEffect::ShowImage` brings it.
    Image {
        item: ItemRef,
        name: String,
        size: Option<u64>,
        dimensions: Option<(u32, u32)>,
        reactions: Vec<String>,
        reaction_images: Vec<ReactionImage>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiEffect {
    /// Report `Msg::Timeout { id }` after `after_ms` milliseconds.
    StartTimer {
        id: TimerId,
        after_ms: u64,
    },
    /// Keys for the focused editor (the composer's or the message view's), in order.
    ReplayKeys(Vec<Key>),
    /// Pasted text for the focused editor (the composer's or the message
    /// view's), inserted as text rather than keys; line breaks are `\n`.
    Paste(String),
    /// Open the full-screen message view.
    OpenView(ViewContent),
    /// Close the message view; edits in its editor are discarded.
    CloseView,
    /// Put the message view's editor in normal mode as edtui's `<Esc>`
    /// does; nothing in normal mode. A key waiting for the next one is
    /// cancelled.
    ViewNormal,
    /// The image of `item` for the open message view, which shows that item.
    ShowImage {
        item: ItemRef,
        bytes: MediaBytes,
    },
    /// The image of the image reaction with the key `url` for the open
    /// message view, which shows that reaction (design, "Image
    /// reactions").
    ShowReactionImage {
        url: String,
        bytes: MediaBytes,
    },
    /// The fetched image of `preview` for the timeline (design, "Images in
    /// the timeline"), an item's own image or a link preview's, which the
    /// tui adapter decodes off the UI thread.
    ShowPreview {
        preview: PreviewRef,
        bytes: MediaBytes,
    },
    /// The image of `preview`, an item's own or a link preview's, could not
    /// be fetched: the timeline leaves it out until the shown timeline
    /// changes.
    PreviewFailed(PreviewRef),
    /// Run `files.opener` with the path of a downloaded file appended.
    OpenPath(String),
    /// Run `files.opener` with the URL appended.
    OpenUrl(String),
    /// Copy to the clipboard (OSC 52) and the shared register.
    Yank(String),
    /// The timeline's composer gets the keys, in insert mode unless `mode`
    /// is `Keep`.
    FocusComposer {
        timeline: TimelineId,
        mode: FocusMode,
    },
    /// Read the timeline's composer text and answer `Msg::Submit`.
    RequestSubmit(TimelineId),
    /// Insert a line break at the composer's cursor.
    InsertNewline(TimelineId),
    /// Replace the composer's text (the message being edited).
    LoadComposer {
        timeline: TimelineId,
        text: String,
    },
    /// Empty the composer.
    ClearComposer(TimelineId),
    /// Replace the `@` token at the composer's cursor with `text` and a space.
    ReplaceMentionToken {
        timeline: TimelineId,
        text: String,
    },
    /// Edit the composer's text in `$VISUAL` or `$EDITOR`.
    ExternalEditor(TimelineId),
    /// Put the composer's editor in normal mode as edtui's `<Esc>` does;
    /// nothing in normal mode. A key waiting for the next one is cancelled.
    ComposerNormal(TimelineId),
    /// In insert mode, delete the word before the composer's cursor with
    /// the blanks after it (from `line::word_start`), or at the start of a
    /// line the line break, as one undo state without a register write;
    /// nothing in other modes.
    DeleteWordBefore(TimelineId),
    /// Empty the composer as one undo state without a register write,
    /// keeping its mode (a visual selection is dropped); nothing when it is
    /// empty. Unlike `ClearComposer`, the editor state stays, so `u` brings
    /// the text back.
    EmptyComposer(TimelineId),
    Quit,
}
