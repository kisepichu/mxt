//! The jump list (design, "Jump list"): the positions before jumps, and
//! `jump.back` and `jump.forward`, which go back to them as nvim's `<C-o>`
//! and `<C-i>` do.

use std::borrow::Cow;
use std::collections::VecDeque;

use super::rooms::RoomSwitch;
use super::timeline::Found;
use super::{App, StatusKind};
use crate::effect::{Effect, UiEffect};
use crate::ids::{EventId, TimelineId, Timestamp};
use crate::resolver::TimerId;
use crate::timeline::ItemRef;

/// How many entries the jump list keeps; the oldest drops first.
const JUMP_LIMIT: usize = 100;

/// The status while older messages load to reach a wait's target, and
/// while `gd` or a link asks where its message is.
pub(super) const LOADING: &str = "Loading older messages…";

/// How long the wait goes on once the room's start is loaded without the
/// target: the SDK may deliver that page's diffs after its
/// `Msg::PaginationDone`.
const GRACE_MS: u64 = 1000;

/// A position: a timeline (a room's main timeline, or a thread shown in its
/// place) and the remote event under its cursor, or the timeline alone when
/// there is none (an empty timeline, a local echo).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Jump {
    timeline: TimelineId,
    event: Option<EventId>,
}

/// The entries, oldest first, for the session only.
#[derive(Default)]
pub(super) struct JumpList {
    entries: VecDeque<Jump>,
    /// The entry the last `jump.back` or `jump.forward` went to;
    /// `entries.len()` at the newest position, after every entry.
    index: usize,
}

/// What [`JumpList::push`] changed, for [`JumpList::take_back`].
struct Pushed {
    added: bool,
    dropped: Option<Jump>,
}

impl JumpList {
    /// Records `jump`, the position before a jump: the entries after the one
    /// `jump.back` or `jump.forward` went to are dropped, `jump` is added
    /// unless the newest entry equals it, and the list is at its newest
    /// position again.
    fn record(&mut self, jump: Jump) {
        self.entries.truncate(self.index.saturating_add(1));
        self.push(jump);
        self.index = self.entries.len();
    }

    /// Adds `jump` unless the newest entry equals it, dropping the oldest
    /// beyond [`JUMP_LIMIT`].
    fn push(&mut self, jump: Jump) -> Pushed {
        if self.entries.back() == Some(&jump) {
            return Pushed {
                added: false,
                dropped: None,
            };
        }
        let dropped = if self.entries.len() == JUMP_LIMIT {
            self.entries.pop_front()
        } else {
            None
        };
        self.entries.push_back(jump);
        Pushed {
            added: true,
            dropped,
        }
    }

    fn take_back(&mut self, pushed: Pushed) {
        if pushed.added {
            self.entries.pop_back();
        }
        if let Some(dropped) = pushed.dropped {
            self.entries.push_front(dropped);
        }
    }

    /// The index after `from` in `direction`, if there is an entry there.
    fn next(&self, from: usize, direction: JumpDirection) -> Option<usize> {
        match direction {
            JumpDirection::Back => from.checked_sub(1),
            JumpDirection::Forward => Some(from + 1).filter(|&next| next < self.entries.len()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum JumpDirection {
    /// `jump.back`, to older entries.
    Back,
    /// `jump.forward`, to newer entries.
    Forward,
}

/// A target that is not loaded: older messages load until it is, until it
/// is absent, or until the shown timeline's start is loaded without it and
/// a grace period passes. The next key or paste, a failed load, opening
/// another room and losing the open room end the wait, and its grace period
/// with it.
pub(super) struct JumpWait {
    target: WaitTarget,
    then: AfterGone,
    /// Whether the opening that the wait follows said the open room's
    /// never-joined note, which the arrival says again (see
    /// [`App::arrived`]).
    note: bool,
    /// The grace period's timer, while the timeline's start is loaded
    /// without the target.
    grace: Option<TimerId>,
}

/// What a wait looks for in the shown timeline (design, "Jump list"): an
/// event, or the remote item sent at a time, for a link to a bridged
/// Discord message, which names no Matrix event. The jump list's entries,
/// `thread.close`, `gd` and links to Matrix messages wait for events.
pub(super) enum WaitTarget {
    Event(EventId),
    /// Settled once the timeline's oldest remote item is older than the
    /// time: the first remote item sent exactly then, else absent; once the
    /// start is loaded, the same choice at the grace period's end (see
    /// [`Timeline::find`](super::timeline::Timeline::find)).
    Time(Timestamp),
}

/// What `gd` or a link looks for, which its status lines name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sought {
    /// The message a reply replies to.
    Reply,
    /// The message a link that `gx` opens names.
    Link,
}

impl Sought {
    /// The error when the message is gone from the timeline that holds it,
    /// or the homeserver does not give it.
    pub(super) fn not_loaded(self) -> &'static str {
        match self {
            Sought::Reply => "The replied-to message is not loaded",
            Sought::Link => "The linked message is not loaded",
        }
    }

    /// The error, before its reason, when asking where the message is
    /// fails.
    pub(super) fn lookup_failed(self) -> &'static str {
        match self {
            Sought::Reply => "Could not look up the replied-to message",
            Sought::Link => "Could not look up the linked message",
        }
    }
}

/// What follows when a wait's target is gone.
#[derive(Clone, Copy)]
pub(super) enum AfterGone {
    /// The jump list goes on to the next entry in `direction` from the one
    /// its index is on, in the open room; `skipped` are the entries skipped
    /// on the way, for the status line.
    Next {
        direction: JumpDirection,
        skipped: Skipped,
    },
    /// The cursor follows the newest message: `thread.close`'s wait for the
    /// root.
    Follow,
    /// The cursor stays where it is, and the status line shows the sought
    /// message's [`Sought::not_loaded`] as an error: the wait of `gd` and
    /// of a link.
    NotLoaded(Sought),
}

impl AfterGone {
    /// What the jump list skipped on the way, for the status line.
    fn skipped(self) -> Option<String> {
        match self {
            AfterGone::Next { skipped, .. } => skipped.text(),
            AfterGone::Follow | AfterGone::NotLoaded(_) => None,
        }
    }

    /// The status while the wait goes on: [`LOADING`], after what the jump
    /// list skipped on the way.
    fn loading(self) -> Cow<'static, str> {
        match self.skipped() {
            Some(skipped) => Cow::Owned(format!("{skipped}; loading older messages…")),
            None => Cow::Borrowed(LOADING),
        }
    }
}

/// The entries skipped on the way, for the status line.
#[derive(Clone, Copy, Default)]
pub(super) struct Skipped {
    /// Entries of rooms that are not in the room list.
    left: usize,
    /// Entries whose event is not in their room's timeline from its start.
    gone: usize,
}

impl Skipped {
    /// `Skipped a jump to a room you left`, `Skipped 2 jumps to messages
    /// that are gone`, …; `None` when nothing was skipped.
    fn text(self) -> Option<String> {
        let count = self.left + self.gone;
        let jumps = match count {
            0 => return None,
            1 => "a jump".to_owned(),
            _ => format!("{count} jumps"),
        };
        let to = match (self.left > 0, self.gone > 0, count == 1) {
            (true, false, true) => "a room you left",
            (true, false, false) => "rooms you left",
            (false, true, true) => "a message that is gone",
            (false, true, false) => "messages that are gone",
            _ => "rooms you left and messages that are gone",
        };
        Some(format!("Skipped {jumps} to {to}"))
    }
}

/// Whether an entry can be gone to now.
enum Reach {
    /// Its room is at this index of the room list.
    Room(usize),
    /// The room is not in the room list.
    Left,
    /// The entry's timeline is the shown one or the open room's main
    /// timeline kept aside for a thread, its start is loaded, and the event
    /// is not there: judged at once, before the move.
    Gone,
}

impl App {
    /// The position a jump records: the shown timeline and the remote event
    /// under its cursor; `None` while no room is open.
    pub(super) fn position(&self) -> Option<Jump> {
        let timeline = self.shown_timeline()?;
        let event = match self.timeline.cursor_item().map(|item| &item.id) {
            Some(ItemRef::Remote(event)) => Some(event.clone()),
            Some(ItemRef::Local(_)) | None => None,
        };
        Some(Jump { timeline, event })
    }

    /// Records the position before a jump: opening another room, opening
    /// or closing a thread, `gg`, `G`, a search, `gd` or a link in the
    /// timeline.
    pub(super) fn record_jump(&mut self) {
        self.record_position(self.position());
    }

    /// Records `jump`, a position taken before the jump that it records
    /// (`gd`'s or a link's, taken when the key was pressed); nothing for
    /// `None`, a position without an open room.
    pub(super) fn record_position(&mut self, jump: Option<Jump>) {
        if let Some(jump) = jump {
            self.jumps.record(jump);
        }
    }

    /// `jump.back` and `jump.forward`. Back from the newest position first
    /// adds the current one, so that `jump.forward` returns to it, as in
    /// nvim. When no entry is left to go to, nothing changes.
    pub(super) fn jump(&mut self, direction: JumpDirection, effects: &mut Vec<Effect>) {
        let pushed =
            if direction == JumpDirection::Back && self.jumps.index == self.jumps.entries.len() {
                self.position().map(|current| self.jumps.push(current))
            } else {
                None
            };
        // The current position is the newest entry now.
        let from = match pushed {
            Some(_) => self.jumps.entries.len() - 1,
            None => self.jumps.index,
        };
        if !self.jump_from(from, direction, Skipped::default(), effects)
            && let Some(pushed) = pushed
        {
            self.jumps.take_back(pushed);
        }
    }

    /// Goes to the first entry after `from` in `direction` that can be gone
    /// to, skipping the others. Whether there was one; otherwise the status
    /// line says so.
    fn jump_from(
        &mut self,
        from: usize,
        direction: JumpDirection,
        mut skipped: Skipped,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let mut index = from;
        while let Some(next) = self.jumps.next(index, direction) {
            index = next;
            match self.reach(&self.jumps.entries[index]) {
                Reach::Room(room) => {
                    self.go_to(index, room, direction, skipped, effects);
                    return true;
                }
                Reach::Left => skipped.left += 1,
                Reach::Gone => skipped.gone += 1,
            }
        }
        let (none, after_skipping) = match direction {
            JumpDirection::Back => ("No older jump", "no older jump"),
            JumpDirection::Forward => ("No newer jump", "no newer jump"),
        };
        let text = match skipped.text() {
            Some(skipped) => format!("{skipped}; {after_skipping}"),
            None => none.to_owned(),
        };
        self.set_status(StatusKind::Error, text);
        false
    }

    fn reach(&self, jump: &Jump) -> Reach {
        let Some(room) = self.rooms.position(&jump.timeline.room) else {
            return Reach::Left;
        };
        match (&jump.event, self.kept_timeline(&jump.timeline)) {
            (Some(event), Some(timeline))
                if timeline.reached_start() && timeline.event_position(event).is_none() =>
            {
                Reach::Gone
            }
            _ => Reach::Room(room),
        }
    }

    /// Goes to the entry at `index`, whose room is at `room` in the room
    /// list: opens it without recording a jump, which focuses the timeline,
    /// shows the entry's timeline (see [`App::show_timeline`]), and puts the
    /// cursor on the entry's event, or makes it follow the newest message
    /// for a timeline alone. An event that is not loaded is waited for
    /// while older messages load.
    fn go_to(
        &mut self,
        index: usize,
        room: usize,
        direction: JumpDirection,
        skipped: Skipped,
        effects: &mut Vec<Effect>,
    ) {
        self.jumps.index = index;
        let Jump { timeline, event } = self.jumps.entries[index].clone();
        let note = self.open_at(room, RoomSwitch::FromJumpList, effects);
        self.show_timeline(&timeline, effects);
        let then = AfterGone::Next { direction, skipped };
        match event {
            Some(event) => self.place_or_wait(WaitTarget::Event(event), then, note, effects),
            None => {
                self.timeline.follow();
                self.arrived(then, note);
            }
        }
    }

    /// Puts the cursor on `target` in the shown timeline, or, when it is
    /// not loaded yet, waits for it while older messages load; `then` says
    /// what follows when it is gone, at once when it is absent. `note`
    /// says that the opening before it said the open room's never-joined
    /// note (see [`App::arrived`]).
    pub(super) fn place_or_wait(
        &mut self,
        target: WaitTarget,
        then: AfterGone,
        note: bool,
        effects: &mut Vec<Effect>,
    ) {
        match self.timeline.find(&target) {
            Found::At(at) => {
                self.place_timeline_cursor(at, effects);
                return self.arrived(then, note);
            }
            Found::Absent => return self.gone(then, effects),
            Found::NotYet => {}
        }
        let text = then.loading();
        // `gd` shows it from its question on; once is enough for
        // `:messages`.
        if self.status().is_none_or(|status| status.text != text) {
            self.set_status(StatusKind::Info, text);
        }
        self.jump_wait = Some(JumpWait {
            target,
            then,
            note,
            grace: None,
        });
        // Loads older messages, or starts the grace period when the start is
        // loaded already (of a main timeline kept aside, say).
        self.wait_longer(effects);
    }

    /// The status once the cursor is where it goes: what was skipped, or
    /// else no [`LOADING`] left on the status line. When `note` says that
    /// the opening the wait follows said the open room's never-joined note,
    /// which [`LOADING`] replaced, the note comes back in its place while
    /// the room's summary still has an `invitee` (design, "Direct messages
    /// the other person never joined").
    fn arrived(&mut self, then: AfterGone, note: bool) {
        if let Some(text) = then.skipped() {
            self.set_status(StatusKind::Info, text);
        } else if note
            && self.status().is_some_and(|status| status.text == LOADING)
            && let Some(text) = self.open_room_note()
        {
            self.set_status(StatusKind::Info, text);
        } else {
            self.clear_loading(LOADING);
        }
    }

    /// Takes `text`, a loading status, off the status line when it shows
    /// it.
    pub(super) fn clear_loading(&mut self, text: &str) {
        if self.status().is_some_and(|status| status.text == text) {
            self.status_shown = false;
        }
    }

    /// Ends the wait, and takes the loading status it shows (see
    /// [`AfterGone::loading`]) off the status line: for opening another
    /// room and losing the open one.
    pub(super) fn end_jump_wait(&mut self) {
        if let Some(wait) = self.jump_wait.take() {
            self.clear_loading(&wait.then.loading());
        }
    }

    /// After the shown timeline changed or a page of older messages
    /// arrived: the wait's target gets the cursor once it is loaded, and is
    /// gone at once when it is absent; otherwise the wait goes on (see
    /// [`App::wait_longer`]).
    pub(super) fn check_jump_wait(&mut self, effects: &mut Vec<Effect>) {
        let Some(wait) = &self.jump_wait else {
            return;
        };
        match self.timeline.find(&wait.target) {
            Found::At(at) => {
                let (then, note) = (wait.then, wait.note);
                self.jump_wait = None;
                self.place_timeline_cursor(at, effects);
                self.arrived(then, note);
            }
            Found::Absent => {
                let then = wait.then;
                self.jump_wait = None;
                self.gone(then, effects);
            }
            Found::NotYet => self.wait_longer(effects),
        }
    }

    /// The wait's target is not loaded yet: more older messages load, or,
    /// once the timeline's start is loaded, the grace period starts, after
    /// which the target is gone (see [`App::jump_grace_over`]).
    fn wait_longer(&mut self, effects: &mut Vec<Effect>) {
        let Some(wait) = &mut self.jump_wait else {
            return;
        };
        if !self.timeline.reached_start() {
            // A reset timeline has its start to load again; the grace
            // period starts anew once it is loaded.
            wait.grace = None;
            return self.paginate(effects);
        }
        if wait.grace.is_none() {
            let id = self.resolver.new_timer();
            wait.grace = Some(id);
            effects.push(Effect::Ui(UiEffect::StartTimer {
                id,
                after_ms: GRACE_MS,
            }));
        }
    }

    /// `Msg::Timeout`: when `id` is the wait's grace timer, a time target
    /// takes the first remote item sent at its time, when one is loaded;
    /// otherwise the target is gone (see [`App::gone`]). Whether `id` was
    /// the wait's timer.
    pub(super) fn jump_grace_over(&mut self, id: TimerId, effects: &mut Vec<Effect>) -> bool {
        let Some(wait) = self.jump_wait.take_if(|wait| wait.grace == Some(id)) else {
            return false;
        };
        let at = match wait.target {
            // Each change of the timeline looked for it.
            WaitTarget::Event(_) => None,
            WaitTarget::Time(time) => self.timeline.first_remote_at(time),
        };
        match at {
            Some(at) => {
                self.place_timeline_cursor(at, effects);
                self.arrived(wait.then, wait.note);
            }
            None => self.gone(wait.then, effects),
        }
        true
    }

    /// The wait's target is gone: the jump list goes on to the next entry
    /// in the same direction, the cursor follows the newest message, or it
    /// stays and the status line says that the message is not loaded.
    fn gone(&mut self, then: AfterGone, effects: &mut Vec<Effect>) {
        match then {
            AfterGone::Next {
                direction,
                mut skipped,
            } => {
                skipped.gone += 1;
                // With no entry left, the room stays open: the jump went
                // there.
                self.jump_from(self.jumps.index, direction, skipped, effects);
            }
            AfterGone::Follow => {
                self.timeline.follow();
                // `thread.close`'s wait follows no opening.
                self.arrived(then, false);
            }
            AfterGone::NotLoaded(sought) => {
                self.set_status(StatusKind::Error, sought.not_loaded());
            }
        }
    }
}
