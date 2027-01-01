//! Messages: what the adapters report to `App::update`.

use crate::ids::{EventId, RoomId, SendId, TimelineId, UserId};
use crate::keys::Key;
use crate::mention::Member;
use crate::resolver::TimerId;
use crate::room::{Invite, NotificationMode, RoomSummary};
use crate::timeline::{ItemRef, MediaBytes, PreviewRef, TimelineDiff};

/// The mode of the edtui editor that has focus, reported with every key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorMode {
    Normal,
    Visual,
    Insert,
    Search,
    /// Normal or visual mode while a key waits for the next one: `f`, `t`
    /// or `r` for its character, an operator (`d`, `c`, `y`) for the rest
    /// of its command, a text object's `i` or `a` for the object, `g` for
    /// `gg`, `"` for the register's name; and after `"_` until its command
    /// ends. The next key goes to the editor without the keymap. Only keys
    /// carry it; the status line shows the editor's own mode.
    AwaitingChar,
}

/// A pane that shows a list of items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    RoomList,
    Timeline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SyncState {
    #[default]
    Starting,
    Synced,
    Offline,
    Retrying,
}

/// How the user is in the room a `MatrixEffect::Join`,
/// `MatrixEffect::CreateDm` or `MatrixEffect::FindRoom` (only `Already`)
/// answered with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinedHow {
    /// The user was in the room before.
    Already,
    /// The user joined it, or accepted its invite.
    Joined,
    /// A new direct message.
    Created,
}

/// Where `MatrixEffect::LocateEvent` found an event (design, "Going to the
/// replied-to message").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventPlace {
    /// In no thread: an entry of the main timeline.
    Main,
    /// A reply in the thread with this root.
    Thread(EventId),
    /// The homeserver refuses the event (404 or 403), or the main timeline
    /// never shows it (a state event, a reaction, a redaction, an edit).
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Msg {
    /// `editor` is `Some` while an editor (composer or message view) has focus.
    Key {
        key: Key,
        editor: Option<EditorMode>,
    },
    /// Text pasted into the terminal (bracketed paste), with its line breaks
    /// as `\n`; `editor` as with `Key`.
    Paste {
        text: String,
        editor: Option<EditorMode>,
    },
    /// A timer from `UiEffect::StartTimer` expired.
    Timeout {
        id: TimerId,
    },
    RoomUpserted(RoomSummary),
    RoomRemoved(RoomId),
    /// The room's notification mode alone (design, "Notification modes"):
    /// its counts and its place in the room list stay as the core has them.
    /// Sent by the room list task when the push rules change, and by the
    /// effect task, with the mode the SDK reads, when a
    /// `MatrixEffect::SetMode` fails.
    RoomModeChanged {
        room: RoomId,
        mode: NotificationMode,
    },
    SyncState(SyncState),
    /// Changes of a timeline, in order; ignored unless it is the open room's
    /// main timeline or its open thread.
    Timeline {
        timeline: TimelineId,
        diffs: Vec<TimelineDiff>,
    },
    /// A `PaginateBackwards` request for `timeline` finished.
    PaginationDone {
        timeline: TimelineId,
        reached_start: bool,
    },
    PaginationFailed {
        timeline: TimelineId,
        error: String,
    },
    /// Sent by the tui adapter after a render changed which items are visible;
    /// `first` and `last` are inclusive indices of the pane's items, which for
    /// the timeline are its entries (`App::timeline`).
    Viewport {
        pane: Pane,
        first: usize,
        last: usize,
    },
    TerminalFocus(bool),
    EffectFailed {
        error: String,
    },
    /// The message of `MatrixEffect::Send` is safe without its draft: the
    /// room's send queue has it, and its local echo shows it, or, for an
    /// edit of a sent message, which has no local echo of its own, the
    /// homeserver accepted it.
    SendQueued {
        id: SendId,
    },
    /// The message of `MatrixEffect::Send` could not be queued, or the
    /// homeserver refused an edit of a sent message for good; `error` is for
    /// the status line.
    SendFailed {
        id: SendId,
        error: String,
    },
    /// The composer's text, answering `UiEffect::RequestSubmit`.
    Submit {
        timeline: TimelineId,
        body: String,
    },
    /// The timeline's composer became empty or non-empty.
    ComposerEdited {
        timeline: TimelineId,
        empty: bool,
    },
    /// The `@` token at the composer's cursor in insert mode changed;
    /// `query` is the text after `@`, `None` without a token.
    MentionQuery {
        timeline: TimelineId,
        query: Option<String>,
    },
    /// An editor, the composer's or the message view's, refused a key, for
    /// the status line as an error, not logged: a register other than the
    /// black hole register `"_`.
    EditorRefused(String),
    /// The room's members, answering `MatrixEffect::LoadMembers`.
    MembersLoaded {
        room: RoomId,
        members: Vec<Member>,
    },
    /// A `MatrixEffect::Download` saved the file at `path`.
    Downloaded {
        path: String,
    },
    /// The image of `item`, answering `MatrixEffect::FetchImage`.
    ImageFetched {
        item: ItemRef,
        bytes: MediaBytes,
    },
    /// `MatrixEffect::FetchImage` for `item` brought no image, for example
    /// because the file is too large to preview.
    ImageUnavailable {
        item: ItemRef,
        reason: String,
    },
    /// The image of the image reaction with the key `url`, answering
    /// `MatrixEffect::FetchReactionImage`.
    ReactionImageFetched {
        url: String,
        bytes: MediaBytes,
    },
    /// The tui adapter's list of the previews it wants for the shown
    /// timeline (design, "Images in the timeline"): the images of the
    /// remote items on or near the timeline pane, an item's own image or a
    /// link preview's, that it neither keeps nor is decoding nor has seen
    /// fail, those on the pane first, then the others by their distance
    /// from it. Sent when the list changes; it replaces the one before.
    PreviewsWanted {
        timeline: TimelineId,
        previews: Vec<PreviewRef>,
    },
    /// The image of `preview` in `room`, an item's own or a link
    /// preview's, for the timeline, answering `MatrixEffect::FetchPreview`.
    PreviewFetched {
        room: RoomId,
        preview: PreviewRef,
        bytes: MediaBytes,
    },
    /// `MatrixEffect::FetchPreview` for `preview` in `room`, an item's own
    /// image or a link preview's, brought no image, for any reason; the
    /// matrix adapter has logged why at `debug`.
    PreviewFailed {
        room: RoomId,
        preview: PreviewRef,
    },
    /// `MatrixEffect::Recover` imported the secrets.
    Recovered,
    /// The configuration's warnings, each as the log has it, sent once
    /// right after `App::new`: each goes into the status line's history
    /// without being shown, then the status line says how many settings
    /// were ignored (design, "Layers").
    ConfigWarnings {
        warnings: Vec<String>,
    },
    /// The histories of the `:` command line and the `/` search lines from
    /// the history file, each oldest first, sent once right after
    /// `App::new`; the newest 100 of each are kept, a repeated line at its
    /// newest place (design, "Line editing").
    HistoryLoaded {
        commands: Vec<String>,
        searches: Vec<String>,
    },
    /// The pending invites, sorted by name; replaces the ones before.
    Invites(Vec<Invite>),
    /// The room of `MatrixEffect::Join`, `MatrixEffect::CreateDm` or
    /// `MatrixEffect::FindRoom` with `target` (for `CreateDm`, the user ID).
    Joined {
        target: String,
        room: RoomId,
        how: JoinedHow,
    },
    /// `MatrixEffect::Join` or `MatrixEffect::FindRoom` with `target`, a
    /// user ID or a link to one, found no direct message with `user`.
    NoDirectMessage {
        target: String,
        user: UserId,
    },
    /// `MatrixEffect::FindRoom` with `target` names a room the user is not
    /// in, or a user whose only direct message is a pending invite; `invite`
    /// is the room ID of the user's pending invite to it, which joining
    /// accepts, else `None` (design, "Links that `gx` opens").
    NotJoined {
        target: String,
        invite: Option<RoomId>,
    },
    /// Where `event` in `room` is, answering `MatrixEffect::LocateEvent`.
    EventLocated {
        room: RoomId,
        event: EventId,
        place: EventPlace,
    },
    /// `MatrixEffect::LocateEvent` for `event` in `room` failed otherwise
    /// than with a 404 or a 403 (no answer in time, a 5xx, a rate limit, a
    /// store error, an unknown room), so where the event is is not known;
    /// `error` is for the status line.
    LocateFailed {
        room: RoomId,
        event: EventId,
        error: String,
    },
}
