//! Links that `message.open` and the link picker open in mxt (design,
//! "Links" and "Discord message links" in "Files and images"): a Matrix
//! link opens its room, through the lookup and, for a room the user is not
//! in, the question of `join.rs`, and goes to its message as `gd` does; a
//! link to a Discord message opens the room that bridges its channel and
//! looks for the message by its time; anything else goes to
//! `files.opener`. Each link opened in mxt records one jump: the room
//! switch's, or, in the open room, the position where `gx` was pressed.

use super::jumps::{AfterGone, Sought, WaitTarget};
use super::rooms::RoomSwitch;
use super::timeline::Found;
use super::{App, StatusKind};
use crate::effect::Effect;
use crate::ids::{EventId, Timestamp};
use crate::link::{Link, MatrixLink, RoomRef};

impl App {
    /// Opens `url`, a link of the message under the cursor: a Matrix link
    /// to a room ID in the room list opens that room; any other Matrix
    /// link, to a room not listed, an alias or a user, goes through the
    /// lookup (see [`App::look_up_link`]); a link to a Discord message whose
    /// channel a listed room bridges opens that room; anything else goes to
    /// `files.opener`. The position where `gx` was pressed is taken before
    /// anything moves the cursor: here for the lookup, and in
    /// [`App::open_linked`] and [`App::open_discord`] for a listed room.
    pub(super) fn open_link(&mut self, url: String, effects: &mut Vec<Effect>) {
        match Link::parse(&url) {
            Link::Matrix(MatrixLink::Room { room, event }) => {
                let listed = match &room {
                    RoomRef::Id(id) => self.rooms.position(id),
                    RoomRef::Alias(_) => None,
                };
                match listed {
                    Some(index) => self.open_linked(index, event, effects),
                    None => {
                        let jump = self.position();
                        self.look_up_link(url, room.as_str().to_owned(), event, jump, effects);
                    }
                }
            }
            Link::Matrix(MatrixLink::User(user)) => {
                let jump = self.position();
                self.look_up_link(url, user.as_str().to_owned(), None, jump, effects);
            }
            Link::Discord(message) => match self.rooms.bridged_room(&message) {
                Some(index) => self.open_discord(index, message.time(), effects),
                None => self.open_url(url, effects),
            },
            Link::Other => self.open_url(url, effects),
        }
    }

    /// Opens the listed room at `index` as `room.open` does, which only
    /// focuses the timeline when it is the open room, then goes to `event`
    /// as `gd` goes to the replied-to message. Opening another room records
    /// the jump; in the open room, going to the message records the
    /// position where `gx` was pressed. A never-joined note that opening
    /// said comes back once the message is placed.
    fn open_linked(&mut self, index: usize, event: Option<EventId>, effects: &mut Vec<Effect>) {
        let switching = self.open_room.as_ref() != Some(&self.rooms.rooms()[index].id);
        let note = self.open_at(index, RoomSwitch::Recorded, effects);
        if let Some(event) = event {
            // Opening the open room moved nothing.
            let jump = if switching { None } else { self.position() };
            self.go_to_event(event, Sought::Link, jump, note, effects);
        }
    }

    /// Opens the room at `index`, which bridges the channel of a link to a
    /// Discord message, shows its main timeline, closing a thread without
    /// recording, and waits for the first message sent at `time` (design,
    /// "Discord message links"). Opening another room records the jump. In
    /// the open room the position where `gx` was pressed is recorded before
    /// the main timeline shows, unless the message is absent from it at
    /// once: a link whose message mxt cannot place records nothing. A
    /// never-joined note that opening said comes back once the message is
    /// placed.
    fn open_discord(&mut self, index: usize, time: Timestamp, effects: &mut Vec<Effect>) {
        let target = WaitTarget::Time(time);
        let then = AfterGone::NotLoaded(Sought::Link);
        if self.open_room.as_ref() == Some(&self.rooms.rooms()[index].id) {
            let main = self
                .thread
                .as_ref()
                .map_or(&self.timeline, |open| &open.main);
            if matches!(main.find(&target), Found::Absent) {
                return self.set_status(StatusKind::Error, Sought::Link.not_loaded());
            }
            self.record_jump();
            self.leave_thread(effects);
        }
        let note = self.open_at(index, RoomSwitch::Recorded, effects);
        self.place_or_wait(target, then, note, effects);
    }
}
