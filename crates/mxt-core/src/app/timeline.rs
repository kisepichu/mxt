//! The shown timeline (the open room's main timeline, or a thread in its
//! place): its diffs, the cursor, back pagination, read receipts, and the
//! message actions on the item under the cursor.

use std::collections::HashSet;

use super::jumps::{AfterGone, Jump, LOADING, Sought, WaitTarget};
use super::{App, Confirm, EventLookup, Focus, Motion, StatusKind, View};
use crate::effect::{Effect, MatrixEffect, UiEffect, ViewContent};
use crate::ids::{EventId, RoomId, TimelineId, Timestamp, UserId};
use crate::msg::{EditorMode, EventPlace, Pane};
use crate::settings::ImagePreview;
use crate::timeline::{
    ItemRef, LinkPreview, MediaBytes, MessageContent, OwnEvent, SendState, TimelineDiff,
    TimelineEntry, TimelineItem, apply_diff, one_line,
};

/// Back pagination starts when the cursor has at most this many older items
/// (design, "Matrix adapter").
const PAGINATE_WITHIN: usize = 10;

/// Why an action that needs the item's remote event refuses a local echo.
pub(super) const NOT_SENT: &str = "Wait until the message is sent";

/// A timeline's state, the open room's main timeline or a thread's; opening
/// a room or a thread starts a new one.
#[derive(Default)]
pub(super) struct Timeline {
    entries: Vec<TimelineEntry>,
    /// The item under the cursor; `None` while the cursor follows the newest item.
    anchor: Option<Anchor>,
    pagination: Pagination,
    /// The event of the last receipt requested.
    receipt: Option<EventId>,
    /// The latest time mxt marked the room read up to since it opened the
    /// room: the timestamp of the item of its latest receipt, or the room's
    /// latest activity at `room.mark_read`. Thread roots with a newer reply
    /// are marked unread (design, "Threads").
    read_up_to: Option<Timestamp>,
    /// In the main timeline, the threads' events that got an unthreaded
    /// receipt since mxt opened the room: a thread opened again sends them
    /// no receipt, so none gets a threaded one too (design, "Threads").
    unthreaded_thread_receipts: HashSet<EventId>,
}

/// An item and its index in the entries.
struct Anchor {
    index: usize,
    item: ItemRef,
}

/// Back pagination of a timeline.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Pagination {
    #[default]
    Idle,
    /// A `PaginateBackwards` request is in flight.
    InFlight,
    /// The timeline's start is loaded.
    ReachedStart,
}

/// Where a wait's target is in a timeline (see [`Timeline::find`]).
pub(super) enum Found {
    /// At this index of the entries.
    At(usize),
    /// Not loaded yet: older messages may bring it.
    NotYet,
    /// Not there, and older messages will not bring it.
    Absent,
}

impl Timeline {
    pub(super) fn entries(&self) -> &[TimelineEntry] {
        &self.entries
    }

    pub(super) fn cursor(&self) -> Option<usize> {
        match &self.anchor {
            Some(anchor) => Some(anchor.index),
            None => newest_item(&self.entries),
        }
    }

    pub(super) fn follows(&self) -> bool {
        self.anchor.is_none()
    }

    /// The cursor follows the newest item again.
    pub(super) fn follow(&mut self) {
        self.anchor = None;
    }

    /// Whether the room's start is loaded.
    pub(super) fn reached_start(&self) -> bool {
        self.pagination == Pagination::ReachedStart
    }

    pub(super) fn read_up_to(&self) -> Option<Timestamp> {
        self.read_up_to
    }

    /// The room is read up to `time`, unless it was read up to a later time.
    pub(super) fn read_up_to_at_least(&mut self, time: Timestamp) {
        self.read_up_to = self.read_up_to.max(Some(time));
    }

    pub(super) fn cursor_item(&self) -> Option<&TimelineItem> {
        self.cursor()
            .and_then(|index| as_item(&self.entries[index]))
    }

    /// Anchors the cursor to the item at `index`.
    fn place(&mut self, index: usize) {
        if let Some(item) = self.entries.get(index).and_then(as_item) {
            self.anchor = Some(Anchor {
                index,
                item: item.id.clone(),
            });
        }
    }

    /// Applies `diffs` in order. An anchored cursor follows its item's index
    /// through them, so inserted older items do not move it to another
    /// message, and a local echo that the SDK removes and replaces by its
    /// remote event in the same batch keeps it.
    fn apply(&mut self, diffs: Vec<TimelineDiff>) {
        let mut index = self.anchor.as_ref().map(|anchor| anchor.index);
        for diff in diffs {
            if matches!(diff, TimelineDiff::Clear | TimelineDiff::Reset(_))
                && self.pagination == Pagination::ReachedStart
            {
                // The new entries may not reach back to the room's start.
                self.pagination = Pagination::Idle;
            }
            if let Some(index) = &mut index {
                *index = shifted(*index, &diff, self.entries.len());
            }
            apply_diff(&mut self.entries, diff);
        }
        if let (Some(anchor), Some(index)) = (self.anchor.take(), index) {
            self.anchor = self.settle(anchor.item, index);
        }
    }

    /// The anchor after a batch of diffs: the item at `index` (where the
    /// anchored item would be), else the item wherever it moved, else the
    /// nearest item at or after `index`, else none (the cursor follows).
    fn settle(&self, item: ItemRef, index: usize) -> Option<Anchor> {
        let is_anchored = |entry: &TimelineEntry| as_item(entry).is_some_and(|i| i.id == item);
        let index = if self.entries.get(index).is_some_and(is_anchored) {
            index
        } else {
            self.entries.iter().position(is_anchored).or_else(|| {
                let after = self.entries.get(index..)?.iter().position(is_item)?;
                Some(index + after)
            })?
        };
        let item = as_item(&self.entries[index])?.id.clone();
        Some(Anchor { index, item })
    }

    pub(super) fn event_position(&self, event: &EventId) -> Option<usize> {
        self.entries.iter().position(|entry| {
            as_item(entry)
                .is_some_and(|item| matches!(&item.id, ItemRef::Remote(id) if id == event))
        })
    }

    /// Where `target` is (design, "Jump list"). An event: at its item, else
    /// not loaded yet. A time `T`: once the oldest remote item is older than
    /// `T`, at the first remote item sent exactly at `T`, else absent; until
    /// then not loaded yet, since a page boundary may split the parts of one
    /// bridged message, which share its time. Local echoes and the entries
    /// that are no items never count.
    pub(super) fn find(&self, target: &WaitTarget) -> Found {
        match target {
            WaitTarget::Event(event) => self.event_position(event).map_or(Found::NotYet, Found::At),
            WaitTarget::Time(time) => match self.remote_items().next() {
                Some((_, oldest)) if oldest.timestamp < *time => {
                    self.first_remote_at(*time).map_or(Found::Absent, Found::At)
                }
                _ => Found::NotYet,
            },
        }
    }

    /// The first remote item sent at `time`.
    pub(super) fn first_remote_at(&self, time: Timestamp) -> Option<usize> {
        self.remote_items()
            .find(|(_, item)| item.timestamp == time)
            .map(|(index, _)| index)
    }

    /// The remote items, oldest first, with their indices.
    fn remote_items(&self) -> impl Iterator<Item = (usize, &TimelineItem)> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                as_item(entry)
                    .filter(|item| matches!(item.id, ItemRef::Remote(_)))
                    .map(|item| (index, item))
            })
    }

    /// The remote item of `event`.
    pub(super) fn event_item(&self, event: &EventId) -> Option<&TimelineItem> {
        self.entries.iter().find_map(|entry| {
            as_item(entry).filter(|item| matches!(&item.id, ItemRef::Remote(id) if id == event))
        })
    }

    /// The newest remote item: the event a receipt goes on, with its
    /// timestamp.
    fn newest_remote_event(&self) -> Option<(&EventId, Timestamp)> {
        self.entries.iter().rev().find_map(|entry| {
            let item = as_item(entry)?;
            match &item.id {
                ItemRef::Remote(event) => Some((event, item.timestamp)),
                ItemRef::Local(_) => None,
            }
        })
    }

    /// Whether the last receipt requested is on the newest remote item and
    /// that item is older than `time`.
    fn read_before(&self, time: Timestamp) -> bool {
        self.newest_remote_event()
            .is_some_and(|(event, at)| self.receipt.as_ref() == Some(event) && at < time)
    }

    /// The `PaginateBackwards` request in flight failed, so another may go
    /// out.
    fn request_ended(&mut self) {
        if self.pagination == Pagination::InFlight {
            self.pagination = Pagination::Idle;
        }
    }
}

impl App {
    /// `Msg::Timeline`: the shown timeline's diffs, and the main timeline's
    /// while a thread is shown, which go to it aside without moving
    /// anything else: no pagination, receipt or jump wait looks at it until
    /// it is shown again. Other timelines' diffs are ignored.
    pub(super) fn timeline_diffs(
        &mut self,
        timeline: &TimelineId,
        diffs: Vec<TimelineDiff>,
        effects: &mut Vec<Effect>,
    ) {
        if let Some(main) = self.main_aside(timeline) {
            return main.apply(diffs);
        }
        if !self.shows(timeline) {
            return;
        }
        self.timeline.apply(diffs);
        self.check_jump_wait(effects);
        self.check_pagination(effects);
        self.check_receipt(effects);
    }

    /// The open room's main timeline while it is kept aside for a thread,
    /// when `timeline` names it.
    fn main_aside(&mut self, timeline: &TimelineId) -> Option<&mut Timeline> {
        if !self.names_open_main(timeline) {
            return None;
        }
        self.thread.as_mut().map(|open| &mut open.main)
    }

    /// The state of `timeline` when the core has it: the shown timeline, or
    /// the open room's main timeline kept aside for a thread.
    pub(super) fn kept_timeline(&self, timeline: &TimelineId) -> Option<&Timeline> {
        if self.shows(timeline) {
            Some(&self.timeline)
        } else if self.names_open_main(timeline) {
            self.thread.as_ref().map(|open| &open.main)
        } else {
            None
        }
    }

    /// Whether `timeline` is the open room's main timeline.
    fn names_open_main(&self, timeline: &TimelineId) -> bool {
        timeline.thread.is_none() && self.open_room.as_ref() == Some(&timeline.room)
    }

    /// `Msg::PaginationDone`. Pagination goes on while the cursor is still
    /// near the oldest item, so a cursor that stays there keeps loading.
    pub(super) fn pagination_done(
        &mut self,
        timeline: &TimelineId,
        reached_start: bool,
        effects: &mut Vec<Effect>,
    ) {
        let pagination = if reached_start {
            Pagination::ReachedStart
        } else {
            Pagination::Idle
        };
        if let Some(main) = self.main_aside(timeline) {
            main.pagination = pagination;
            return;
        }
        if !self.shows(timeline) {
            return;
        }
        self.timeline.pagination = pagination;
        self.check_jump_wait(effects);
        self.check_pagination(effects);
    }

    /// `Msg::PaginationFailed`. The next cursor move or timeline change may
    /// request again, so a persistent failure does not repeat in a loop. A
    /// failure of the main timeline kept aside says nothing: the timeline
    /// on the pane loads.
    pub(super) fn pagination_failed(&mut self, timeline: &TimelineId, error: String) {
        if let Some(main) = self.main_aside(timeline) {
            main.request_ended();
            return;
        }
        if !self.shows(timeline) {
            return;
        }
        self.timeline.request_ended();
        // The failure's status says why the jump stops short.
        self.jump_wait = None;
        self.set_status(
            StatusKind::Error,
            format!("Could not load older messages: {error}"),
        );
    }

    /// Moves the timeline cursor among items, clamped, without wrapping.
    /// Moving up leaves the follow mode; reaching the newest item moving down
    /// returns to it.
    pub(super) fn move_timeline_cursor(&mut self, motion: Motion, effects: &mut Vec<Effect>) {
        let Some(cursor) = self.timeline.cursor() else {
            return;
        };
        if matches!(motion, Motion::First | Motion::Last) {
            // `gg` and `G` are jumps (design, "Jump list").
            self.record_jump();
        }
        let half_pages =
            |count: u32| (count as usize).saturating_mul(self.half_page(Pane::Timeline));
        let entries = self.timeline.entries();
        let newest = newest_item(entries);
        let (target, down) = match motion {
            Motion::Up(count) => (older(entries, cursor, count as usize), false),
            Motion::HalfPageUp(count) => (older(entries, cursor, half_pages(count)), false),
            Motion::Down(count) => (newer(entries, cursor, count as usize), true),
            Motion::HalfPageDown(count) => (newer(entries, cursor, half_pages(count)), true),
            Motion::First => (entries.iter().position(is_item).unwrap_or(cursor), false),
            Motion::Last => (newest.unwrap_or(cursor), true),
        };
        if down && Some(target) == newest {
            self.timeline.anchor = None;
        } else {
            self.timeline.place(target);
        }
        self.check_pagination(effects);
    }

    /// Anchors the timeline cursor to the item at `index` (a search match, a
    /// reply target).
    pub(super) fn place_timeline_cursor(&mut self, index: usize, effects: &mut Vec<Effect>) {
        self.timeline.place(index);
        self.check_pagination(effects);
    }

    /// Requests back pagination when the cursor has at most
    /// [`PAGINATE_WITHIN`] older items, or there are no items yet, unless the
    /// room's start is loaded or a request is in flight.
    fn check_pagination(&mut self, effects: &mut Vec<Effect>) {
        let timeline = &self.timeline;
        let older = timeline.cursor().map_or(0, |cursor| {
            timeline.entries[..cursor]
                .iter()
                .filter(|entry| is_item(entry))
                .take(PAGINATE_WITHIN + 1)
                .count()
        });
        if older <= PAGINATE_WITHIN {
            self.paginate(effects);
        }
    }

    /// Requests back pagination of the shown timeline, unless its start is
    /// loaded or a request is in flight.
    pub(super) fn paginate(&mut self, effects: &mut Vec<Effect>) {
        let Some(timeline) = self.shown_timeline() else {
            return;
        };
        if self.timeline.pagination == Pagination::Idle {
            self.timeline.pagination = Pagination::InFlight;
            effects.push(Effect::Matrix(MatrixEffect::PaginateBackwards(timeline)));
        }
    }

    /// Requests a receipt for the newest remote event once (design, "Read
    /// receipts") while the terminal is focused and the timeline's last
    /// viewport includes the newest item, clears the room's counts (design,
    /// "Optimistic clearing"), and marks the room read up to the event's
    /// time for the thread roots' marks. A thread's receipt is threaded,
    /// clears nothing and marks nothing read, unless the main timeline is
    /// read to its newest message and that is older than the thread's
    /// event: then it is unthreaded and does both (design, "Threads"). The
    /// root alone gets none: it is in the main timeline, whose receipt
    /// covers it. Nor does an event that got a thread's unthreaded receipt
    /// since the room opened, when its thread opens again: that receipt
    /// read it, and the homeserver drops a threaded one next to it.
    pub(super) fn check_receipt(&mut self, effects: &mut Vec<Effect>) {
        let (Some(room), Some(viewport)) = (&self.open_room, self.timeline_viewport) else {
            return;
        };
        if !self.terminal_focused {
            return;
        }
        let Some(newest) = newest_item(self.timeline.entries()) else {
            return;
        };
        if !(viewport.first..=viewport.last).contains(&newest) {
            return;
        }
        let root = self.thread.as_ref().map(|open| &open.root);
        let Some((event, time)) = self.timeline.newest_remote_event().filter(|&(event, _)| {
            self.timeline.receipt.as_ref() != Some(event) && root != Some(event)
        }) else {
            return;
        };
        let (room, event) = (room.clone(), event.clone());
        self.timeline.receipt = Some(event.clone());
        let Some(open) = &mut self.thread else {
            self.timeline.read_up_to_at_least(time);
            self.clear_room_unread(&room, Some(time));
            return effects.push(Effect::Matrix(MatrixEffect::SendReceipt { room, event }));
        };
        if open.main.unthreaded_thread_receipts.contains(&event) {
            return;
        }
        let unthreaded = open.main.read_before(time);
        if unthreaded {
            open.main.unthreaded_thread_receipts.insert(event.clone());
            open.main.read_up_to_at_least(time);
        }
        effects.push(Effect::Matrix(MatrixEffect::SendThreadReceipt {
            room: room.clone(),
            root: open.root.clone(),
            event,
            unthreaded,
        }));
        if unthreaded {
            self.clear_room_unread(&room, Some(time));
        }
    }

    /// `message.view`: the item in the full-screen view. An image or a
    /// sticker shows its details (a sticker's body as its name), and its
    /// image is fetched unless previews are off; other items show their
    /// text, with the search's matches on it while the highlight is shown,
    /// and a text message, a notice or an emote its link previews in full
    /// (`LinkPreview::view_text`; design, "Link previews in the message
    /// view"). Either comes with the lines of who reacted
    /// (`reaction_lines`) and the message's image reactions, whose images
    /// are fetched unless previews are off (design, "Image reactions"),
    /// which the view shows as they are now: it is a snapshot. An image or
    /// a sticker that is still a local echo is refused: the adapter fetches
    /// media by remote event. Keys resolved again after it are resolved in
    /// normal mode, the mode the tui opens the view's editor in.
    pub(super) fn view_message(&mut self, effects: &mut Vec<Effect>) {
        let (Some(room), Some(item)) = (&self.open_room, self.timeline.cursor_item()) else {
            return;
        };
        let reaction_images: Vec<_> = item.reaction_images().collect();
        let urls: Vec<String> = reaction_images
            .iter()
            .map(|image| image.url.clone())
            .collect();
        let content = match &item.content {
            MessageContent::Image { .. } | MessageContent::Sticker { .. }
                if matches!(item.id, ItemRef::Local(_)) =>
            {
                return self.set_status(StatusKind::Error, NOT_SENT);
            }
            MessageContent::Image {
                name,
                size,
                dimensions,
            } => ViewContent::Image {
                item: item.id.clone(),
                name: name.clone(),
                size: *size,
                dimensions: *dimensions,
                reactions: reaction_lines(item, &self.me),
                reaction_images,
            },
            MessageContent::Sticker { body, dimensions } => ViewContent::Image {
                item: item.id.clone(),
                name: body.clone(),
                size: None,
                dimensions: *dimensions,
                reactions: reaction_lines(item, &self.me),
                reaction_images,
            },
            content => {
                let text = content.plain_text();
                let matches = match &self.highlight {
                    Some(needle) => needle.find_in(&text),
                    None => Vec::new(),
                };
                // MSC4095 allows previews on every `msgtype`, but only a
                // text message, a notice and an emote show them here; the
                // others show their text as before.
                let previews = match content {
                    MessageContent::Text { .. }
                    | MessageContent::Notice(_)
                    | MessageContent::Emote(_) => item
                        .link_previews
                        .iter()
                        .map(LinkPreview::view_text)
                        .collect(),
                    MessageContent::Image { .. }
                    | MessageContent::File { .. }
                    | MessageContent::Sticker { .. }
                    | MessageContent::Redacted
                    | MessageContent::Undecryptable
                    | MessageContent::Unsupported { .. } => Vec::new(),
                };
                ViewContent::Text {
                    text,
                    matches,
                    previews,
                    reactions: reaction_lines(item, &self.me),
                    reaction_images,
                }
            }
        };
        let images = self.settings.image_preview != ImagePreview::Off;
        let fetch = matches!(content, ViewContent::Image { .. }) && images;
        effects.push(Effect::Ui(UiEffect::OpenView(content)));
        if fetch {
            effects.push(Effect::Matrix(MatrixEffect::FetchImage {
                room: room.clone(),
                item: item.id.clone(),
            }));
        }
        if images {
            effects.extend(
                urls.iter().map(|url| {
                    Effect::Matrix(MatrixEffect::FetchReactionImage { url: url.clone() })
                }),
            );
        }
        self.view = Some(View::Message {
            item: item.id.clone(),
            reaction_images: urls,
        });
        self.editor = Some(EditorMode::Normal);
    }

    /// `help.commands`, `help.keymap` and `status.messages`: `text` in the
    /// full-screen view, in place of an open view. Keys resolved again
    /// after it are resolved in normal mode, as after `message.view`.
    pub(super) fn view_help(&mut self, text: String, effects: &mut Vec<Effect>) {
        let content = ViewContent::Text {
            text,
            matches: Vec::new(),
            previews: Vec::new(),
            reactions: Vec::new(),
            reaction_images: Vec::new(),
        };
        effects.push(Effect::Ui(UiEffect::OpenView(content)));
        self.view = Some(View::Help);
        self.editor = Some(EditorMode::Normal);
    }

    /// `view.close`.
    pub(super) fn close_view(&mut self, effects: &mut Vec<Effect>) {
        if self.view.take().is_some() {
            effects.push(Effect::Ui(UiEffect::CloseView));
        }
    }

    /// `view.leave`: in the view editor's visual mode, the tui puts the
    /// editor in normal mode with the cursor where it is, as vim's `<Esc>`
    /// does, and keys resolved again after it are resolved in normal mode;
    /// otherwise `view.close`.
    pub(super) fn leave_view(&mut self, effects: &mut Vec<Effect>) {
        if self.view.is_some() && self.editor == Some(EditorMode::Visual) {
            effects.push(Effect::Ui(UiEffect::ViewNormal));
            self.editor = Some(EditorMode::Normal);
        } else {
            self.close_view(effects);
        }
    }

    /// Whether the open view is the message view of `item`.
    fn shows_message(&self, item: &ItemRef) -> bool {
        matches!(&self.view, Some(View::Message { item: viewed, .. }) if viewed == item)
    }

    /// `Msg::ImageFetched`: only for the item the open view shows; an image
    /// for a closed view or another item is dropped.
    pub(super) fn image_fetched(
        &mut self,
        item: ItemRef,
        bytes: MediaBytes,
        effects: &mut Vec<Effect>,
    ) {
        if self.shows_message(&item) {
            effects.push(Effect::Ui(UiEffect::ShowImage { item, bytes }));
        }
    }

    /// `Msg::ReactionImageFetched`: only while the open view shows an image
    /// reaction with the key `url`; otherwise dropped.
    pub(super) fn reaction_image_fetched(
        &mut self,
        url: String,
        bytes: MediaBytes,
        effects: &mut Vec<Effect>,
    ) {
        if let Some(View::Message {
            reaction_images, ..
        }) = &self.view
            && reaction_images.contains(&url)
        {
            effects.push(Effect::Ui(UiEffect::ShowReactionImage { url, bytes }));
        }
    }

    /// `Msg::ImageUnavailable`: the reason, while the view shows the item.
    /// Info, because the reason is expected (the file is too large to
    /// preview); a failed fetch comes as `Msg::EffectFailed`.
    pub(super) fn image_unavailable(&mut self, item: &ItemRef, reason: &str) {
        if self.shows_message(item) {
            self.set_status(StatusKind::Info, format!("No image preview: {reason}"));
        }
    }

    /// `message.open`: downloads an attachment, opens the only link the
    /// message offers (see [`RichText::links`](crate::rich::RichText::links))
    /// with [`App::open_link`], or picks one of several. An attachment that
    /// is still a local echo is refused: the adapter downloads by remote
    /// event. A download shows `Downloading <name>` until it is saved, which
    /// takes a while for a large file.
    pub(super) fn open_message(&mut self, effects: &mut Vec<Effect>) {
        let (Some(room), Some(item)) = (&self.open_room, self.timeline.cursor_item()) else {
            return;
        };
        let mut links: Vec<String> = match &item.content {
            MessageContent::Image { name, .. } | MessageContent::File { name, .. } => {
                if let ItemRef::Local(_) = item.id {
                    return self.set_status(StatusKind::Error, NOT_SENT);
                }
                effects.push(Effect::Matrix(MatrixEffect::Download {
                    room: room.clone(),
                    item: item.id.clone(),
                }));
                return self.set_status(StatusKind::Info, format!("Downloading {name}"));
            }
            MessageContent::Text { rich, .. }
            | MessageContent::Notice(rich)
            | MessageContent::Emote(rich) => rich.links().into_iter().map(str::to_owned).collect(),
            MessageContent::Sticker { .. }
            | MessageContent::Redacted
            | MessageContent::Undecryptable
            | MessageContent::Unsupported { .. } => Vec::new(),
        };
        if links.len() > 1 {
            return self.pick_link(links);
        }
        match links.pop() {
            Some(url) => self.open_link(url, effects),
            None => self.set_status(StatusKind::Error, "Nothing to open"),
        }
    }

    /// Opens `url` with `files.opener`; the timeline may show only its link
    /// text, so the status line shows where it goes.
    pub(super) fn open_url(&mut self, url: String, effects: &mut Vec<Effect>) {
        self.set_status(StatusKind::Info, format!("Opening {url}"));
        effects.push(Effect::Ui(UiEffect::OpenUrl(url)));
    }

    /// `Msg::Downloaded`: opens the saved file.
    pub(super) fn downloaded(&mut self, path: String, effects: &mut Vec<Effect>) {
        self.set_status(StatusKind::Info, format!("Saved {path}"));
        effects.push(Effect::Ui(UiEffect::OpenPath(path)));
    }

    /// `file.upload`: sends the file at `path` into the shown timeline, the
    /// open room's or its thread's.
    pub(super) fn upload(&mut self, path: &str, effects: &mut Vec<Effect>) {
        match self.shown_timeline() {
            Some(timeline) => effects.push(Effect::Matrix(MatrixEffect::Upload {
                timeline,
                path: path.to_owned(),
            })),
            None => self.set_status(StatusKind::Error, "No room is open"),
        }
    }

    /// Starts a new timeline when another room or no room is open, and closes
    /// what belongs to the previous one: its open thread, which it
    /// unsubscribes, its viewport, which must not count for the new room's
    /// entries before the new room is drawn, the wait for a jump's message
    /// and the question of `gd` or a link, with the loading status they
    /// show, the previews it wants (those in flight keep their slots until
    /// answered), a message view (a help view stays), the picker, a
    /// confirmation, the focus and mention menu of its composer, and the
    /// search highlight, which the next search shows again. Runs while the
    /// previous room is still the open one.
    pub(super) fn reset_timeline(&mut self, effects: &mut Vec<Effect>) {
        if let (Some(open), Some(room)) = (self.thread.take(), &self.open_room) {
            effects.push(Effect::Matrix(MatrixEffect::UnsubscribeThread {
                room: room.clone(),
                root: open.root,
            }));
        }
        self.timeline = Timeline::default();
        self.timeline_viewport = None;
        self.end_jump_wait();
        if self.event_lookup.take().is_some() {
            self.clear_loading(LOADING);
        }
        self.drop_wanted_previews();
        self.highlight = None;
        if matches!(self.view, Some(View::Message { .. })) {
            self.close_view(effects);
        }
        self.picker = None;
        self.confirm = None;
        self.mention_menu = None;
        if self.focus == Focus::Composer {
            self.focus = Focus::Timeline;
        }
    }

    /// `message.yank`: the item's plain text.
    pub(super) fn yank_message(&mut self, effects: &mut Vec<Effect>) {
        if let Some(item) = self.timeline.cursor_item() {
            effects.push(Effect::Ui(UiEffect::Yank(item.content.plain_text())));
        }
    }

    /// `message.goto_reply` (design, "Going to the replied-to message"):
    /// goes to the message that the item under the cursor replies to, with
    /// the position its jump records taken now (see [`App::go_to_event`]).
    pub(super) fn goto_reply(&mut self, effects: &mut Vec<Effect>) {
        let Some(item) = self.timeline.cursor_item() else {
            return;
        };
        let Some(reply) = &item.reply else {
            return self.set_status(StatusKind::Error, "The message is not a reply");
        };
        let event = reply.event.clone();
        let jump = self.position();
        self.go_to_event(event, Sought::Reply, jump, false, effects);
    }

    /// Goes to `event` of the open room and records `jump`, a position the
    /// caller took before anything moved (`None` when a room switch has
    /// recorded the jump). `note` says that the opening before it said the
    /// open room's never-joined note, which the message's arrival says
    /// again (see [`App::arrived`]). The cursor goes onto the message when
    /// the shown timeline holds it. From a thread, when the main timeline
    /// kept aside holds it, the thread closes as going to a jump list entry
    /// without a thread does. Otherwise the adapter is asked where it is,
    /// with `Loading older messages…` from then on, and the answer goes on
    /// (see [`App::event_located`]).
    pub(super) fn go_to_event(
        &mut self,
        event: EventId,
        sought: Sought,
        jump: Option<Jump>,
        note: bool,
        effects: &mut Vec<Effect>,
    ) {
        if let Some(index) = self.timeline.event_position(&event) {
            self.record_position(jump);
            return self.place_timeline_cursor(index, effects);
        }
        if self
            .thread
            .as_ref()
            .is_some_and(|open| open.main.event_position(&event).is_some())
        {
            self.record_position(jump);
            self.leave_thread(effects);
            let target = WaitTarget::Event(event);
            return self.place_or_wait(target, AfterGone::NotLoaded(sought), note, effects);
        }
        let Some(room) = self.open_room.clone() else {
            return;
        };
        self.set_status(StatusKind::Info, LOADING);
        self.event_lookup = Some(EventLookup {
            room: room.clone(),
            event: event.clone(),
            sought,
            jump,
            note,
        });
        effects.push(Effect::Matrix(MatrixEffect::LocateEvent { room, event }));
    }

    /// `Msg::EventLocated`, for the question of [`App::go_to_event`] while
    /// it holds. Unless the homeserver does not give the message or the
    /// main timeline never shows it (`Unknown`: not loaded, no jump), the
    /// jump is recorded, the position taken when the key was pressed (a
    /// message that arrived since may have moved a cursor that follows the
    /// newest message), and the timeline that holds the message is shown
    /// as going to a jump list entry shows it: its thread, in place of the
    /// main timeline or of another thread, or the main timeline, closing a
    /// thread. Older messages load there until the message arrives; when
    /// the timeline's start loads without it, it is not loaded.
    pub(super) fn event_located(
        &mut self,
        room: &RoomId,
        event: &EventId,
        place: EventPlace,
        effects: &mut Vec<Effect>,
    ) {
        let Some(lookup) = self.take_event_lookup(room, event) else {
            return;
        };
        let thread = match place {
            EventPlace::Thread(root) => Some(root),
            EventPlace::Main => None,
            EventPlace::Unknown => {
                return self.set_status(StatusKind::Error, lookup.sought.not_loaded());
            }
        };
        self.record_position(lookup.jump);
        let timeline = TimelineId {
            room: room.clone(),
            thread,
        };
        self.show_timeline(&timeline, effects);
        let target = WaitTarget::Event(event.clone());
        let then = AfterGone::NotLoaded(lookup.sought);
        self.place_or_wait(target, then, lookup.note, effects);
    }

    /// `Msg::LocateFailed`, for the question of [`App::go_to_event`] while
    /// it holds: where the message is stays unknown, so nothing moves or
    /// loads, and no jump is recorded.
    pub(super) fn locate_failed(&mut self, room: &RoomId, event: &EventId, error: &str) {
        if let Some(lookup) = self.take_event_lookup(room, event) {
            let failed = lookup.sought.lookup_failed();
            self.set_status(StatusKind::Error, format!("{failed}: {error}"));
        }
    }

    /// The question of [`App::go_to_event`], taken when an answer is for
    /// its room and event.
    fn take_event_lookup(&mut self, room: &RoomId, event: &EventId) -> Option<EventLookup> {
        self.event_lookup
            .take_if(|lookup| lookup.room == *room && lookup.event == *event)
    }

    /// `message.delete`: the user's own item under the cursor, after `y` in
    /// `CONFIRM` mode, because a redaction cannot be undone. A deleted item
    /// is refused.
    pub(super) fn delete_message(&mut self) {
        let (Some(room), Some(item)) = (&self.open_room, self.timeline.cursor_item()) else {
            return;
        };
        if item.content == MessageContent::Redacted {
            return self.set_status(StatusKind::Error, "The message is deleted");
        }
        let Some(own) = OwnEvent::new(item, &self.me) else {
            return self.set_status(StatusKind::Error, "You can only delete your own messages");
        };
        self.confirm = Some(Confirm::Redact {
            room: room.clone(),
            item: own.item().clone(),
        });
    }

    /// `message.resend`: the failed local echo under the cursor.
    pub(super) fn resend_message(&mut self, effects: &mut Vec<Effect>) {
        let failed = match (&self.open_room, self.timeline.cursor_item()) {
            (
                Some(room),
                Some(TimelineItem {
                    id: ItemRef::Local(txn),
                    send_state: Some(SendState::Failed { .. }),
                    ..
                }),
            ) => Some((room.clone(), txn.clone())),
            _ => None,
        };
        match failed {
            Some((room, txn)) => effects.push(Effect::Matrix(MatrixEffect::Resend { room, txn })),
            None => self.set_status(StatusKind::Error, "Nothing to resend"),
        }
    }
}

/// The message view's lines of who reacted to `item` (design, "Who
/// reacted"): one per reaction in the order the timeline shows them,
/// `<label> <names>`, the label the key or `[image <place>]` (see
/// [`ReactionGroup::label`](crate::timeline::ReactionGroup::label)), the
/// senders in their order (oldest first) joined by `, `, each written
/// `you` when it is `me`, else as its name, else as its user ID. A line
/// break in a name or a key would split its line, so each control
/// character and each line or paragraph separator in them is written as a
/// space.
fn reaction_lines(item: &TimelineItem, me: &UserId) -> Vec<String> {
    item.shown_reactions()
        .iter()
        .enumerate()
        .map(|(index, group)| {
            let mut line = one_line(&group.label(index + 1)).into_owned();
            for (n, sender) in group.senders.iter().enumerate() {
                line.push_str(if n == 0 { " " } else { ", " });
                let name = if sender.user == *me {
                    "you"
                } else {
                    sender.name.as_deref().unwrap_or(sender.user.as_str())
                };
                line.push_str(&one_line(name));
            }
            line
        })
        .collect()
}

fn as_item(entry: &TimelineEntry) -> Option<&TimelineItem> {
    match entry {
        TimelineEntry::Item(item) => Some(item),
        _ => None,
    }
}

fn is_item(entry: &TimelineEntry) -> bool {
    matches!(entry, TimelineEntry::Item(_))
}

fn newest_item(entries: &[TimelineEntry]) -> Option<usize> {
    entries.iter().rposition(is_item)
}

/// The item `count` items older than the one at `from`, or the oldest item.
fn older(entries: &[TimelineEntry], from: usize, count: usize) -> usize {
    (0..from)
        .rev()
        .filter(|&index| is_item(&entries[index]))
        .take(count)
        .last()
        .unwrap_or(from)
}

/// The item `count` items newer than the one at `from`, or the newest item.
fn newer(entries: &[TimelineEntry], from: usize, count: usize) -> usize {
    (from + 1..entries.len())
        .filter(|&index| is_item(&entries[index]))
        .take(count)
        .last()
        .unwrap_or(from)
}

/// Where the entry at `index` is after `diff`, which applies to `len`
/// entries. If the diff removes the entry, the index of the entry that takes
/// its place. An insert at `index` itself does not shift it: the SDK replaces
/// a local echo by removing it and inserting its remote event at the same
/// index, and an entry still there after the insert is found by its ID.
fn shifted(index: usize, diff: &TimelineDiff, len: usize) -> usize {
    match *diff {
        TimelineDiff::PushFront(_) => index + 1,
        TimelineDiff::PopFront if len > 0 => index.saturating_sub(1),
        TimelineDiff::Insert(at, _) if at <= len && at < index => index + 1,
        TimelineDiff::Remove(at) if at < len && at < index => index - 1,
        _ => index,
    }
}
