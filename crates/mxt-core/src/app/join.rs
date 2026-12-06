//! `:join` (design, "Joining rooms and direct messages"): reading its
//! target, the pending invites, the wait for the adapter's answer, the
//! question before a new direct message is created, and for a link that
//! `gx` opens, the lookup of its room and the question before it joins one
//! ("Links that `gx` opens").

use super::jumps::{Jump, Sought};
use super::rooms::RoomSwitch;
use super::{App, Confirm, StatusKind};
use crate::effect::{Effect, MatrixEffect};
use crate::fuzzy;
use crate::ids::{EventId, RoomId, UserId};
use crate::link;
use crate::msg::JoinedHow;
use crate::room::Invite;

/// The status while the adapter answers a `MatrixEffect::Join`.
const JOINING: &str = "Joining…";
/// The status while the adapter answers a `MatrixEffect::CreateDm`.
const CREATING: &str = "Creating a direct message…";

/// The answer the core waits for: the one to its latest `:join`, `y` or
/// link that `gx` looks up. The next key or paste ends the wait.
pub(super) enum JoinWait {
    /// The adapter's answer to the effect with this target; `link` when a
    /// link sent it.
    Answer {
        target: String,
        link: Option<LinkOpen>,
    },
    /// The answered room, which opens once the room list has it, and then
    /// goes to the link's message.
    Room {
        room: RoomId,
        how: JoinedHow,
        link: Option<LinkOpen>,
    },
}

/// A link that `gx` opens once its room does.
pub(super) struct LinkOpen {
    /// The effect whose answer the wait is for.
    asked: Asked,
    /// For the lookup, the alias, room ID or user ID the link names, which
    /// `Looking up …` and the question show; after `y`, the question's
    /// name, which may be the pending invite's.
    name: String,
    /// The message the link names, which the cursor goes to.
    event: Option<EventId>,
    /// The position where `gx` was pressed, which the jump records when
    /// the room is the open one; `None` after the question, since a room
    /// not joined is never the open one and opening it records the jump.
    jump: Option<Jump>,
}

/// The effect a link's wait is for: a late answer to an earlier lookup of
/// the same link, which `y`'s join also waits for by the link as written,
/// must not ask again.
enum Asked {
    /// `MatrixEffect::FindRoom`, whose `Msg::NotJoined` asks.
    Find,
    /// `MatrixEffect::Join` after `y`.
    Join,
}

impl App {
    /// `room.join`: an alias, a room ID, a user ID, a matrix.to link or a
    /// `matrix:` URI by its form goes to the adapter as typed, except that
    /// a room ID of a listed room opens at once; anything else is the name
    /// of a pending invite, whose room ID goes to the adapter.
    pub(super) fn join(&mut self, argument: &str, effects: &mut Vec<Effect>) {
        let target = if has_target_form(argument) {
            let room = RoomId::new(argument);
            if argument.starts_with('!') && self.rooms.get(&room).is_some() {
                return self.open_id(&room, effects);
            }
            argument.to_owned()
        } else {
            match invite_named(&self.invites, argument) {
                Ok(invite) => invite.room.to_string(),
                Err(error) => return self.set_status(StatusKind::Error, error),
            }
        };
        self.set_status(StatusKind::Info, JOINING);
        self.join_wait = Some(JoinWait::Answer {
            target: target.clone(),
            link: None,
        });
        effects.push(Effect::Matrix(MatrixEffect::Join { target }));
    }

    /// `y` to the question: the adapter looks once more and creates the
    /// direct message only when it still finds none.
    pub(super) fn create_dm(&mut self, user: UserId, effects: &mut Vec<Effect>) {
        self.set_status(StatusKind::Info, CREATING);
        self.join_wait = Some(JoinWait::Answer {
            target: user.to_string(),
            link: None,
        });
        effects.push(Effect::Matrix(MatrixEffect::CreateDm { user }));
    }

    /// A link to a room that is not in the room list, or to a user: the
    /// adapter finds its room without joining or creating anything, and
    /// the answer opens it, asks before it joins, or asks before it
    /// creates a direct message. `target` is the link as written, `name`
    /// what it names, `event` its message, and `jump` the position where
    /// `gx` was pressed.
    pub(super) fn look_up_link(
        &mut self,
        target: String,
        name: String,
        event: Option<EventId>,
        jump: Option<Jump>,
        effects: &mut Vec<Effect>,
    ) {
        self.set_status(StatusKind::Info, looking_up(&name));
        self.join_wait = Some(JoinWait::Answer {
            target: target.clone(),
            link: Some(LinkOpen {
                asked: Asked::Find,
                name,
                event,
                jump,
            }),
        });
        effects.push(Effect::Matrix(MatrixEffect::FindRoom { target }));
    }

    /// `y` to `Join <room>? (y/n)`: joins `join`, the link as written or
    /// the pending invite's room ID, which accepts it; the answered room
    /// opens and goes to `event`.
    pub(super) fn join_link(
        &mut self,
        join: String,
        name: String,
        event: Option<EventId>,
        effects: &mut Vec<Effect>,
    ) {
        self.set_status(StatusKind::Info, JOINING);
        self.join_wait = Some(JoinWait::Answer {
            target: join.clone(),
            link: Some(LinkOpen {
                asked: Asked::Join,
                name,
                event,
                jump: None,
            }),
        });
        effects.push(Effect::Matrix(MatrixEffect::Join { target: join }));
    }

    /// `Msg::Joined`: the room opens now or once it is listed, when `target`
    /// is the one waited for.
    pub(super) fn joined(
        &mut self,
        target: &str,
        room: RoomId,
        how: JoinedHow,
        effects: &mut Vec<Effect>,
    ) {
        if let Some(JoinWait::Answer { link, .. }) = self.take_wait_for(target) {
            self.join_wait = Some(JoinWait::Room { room, how, link });
            self.open_joined(effects);
        }
    }

    /// Opens the answered room once the room list has it, which ends the
    /// wait, with the status that says how the user got there, then goes
    /// to the link's message. The jump is the room switch's, or, for the
    /// open room (an alias link to it comes back `Already`), the position
    /// where `gx` was pressed. After `Already` the never-joined note that
    /// `open_at` sets stays, since it is not `Joining…`, `Creating a direct
    /// message…` or `Looking up …`, which are hidden, and it comes back once
    /// the link's message is placed; `Joined` and `Created` replace it with
    /// their status.
    pub(super) fn open_joined(&mut self, effects: &mut Vec<Effect>) {
        let Some(JoinWait::Room { room, how, .. }) = &self.join_wait else {
            return;
        };
        let Some(index) = self.rooms.position(room) else {
            return;
        };
        let status = match how {
            JoinedHow::Already => None,
            JoinedHow::Joined => Some(format!("Joined {}", self.rooms.rooms()[index].name)),
            JoinedHow::Created => Some("Created a direct message".to_owned()),
        };
        let switching = self.open_room.as_ref() != Some(room);
        let Some(JoinWait::Room { link, .. }) = self.join_wait.take() else {
            return;
        };
        let note = self.open_at(index, RoomSwitch::Recorded, effects) && status.is_none();
        match status {
            Some(status) => self.set_status(StatusKind::Info, status),
            None => {
                let looking = link.as_ref().map(|link| looking_up(&link.name));
                if self.status().is_some_and(|shown| {
                    shown.text == JOINING
                        || shown.text == CREATING
                        || looking.as_ref() == Some(&shown.text)
                }) {
                    self.status_shown = false;
                }
            }
        }
        if let Some(LinkOpen {
            event: Some(event),
            jump,
            ..
        }) = link
        {
            let jump = if switching { None } else { jump };
            self.go_to_event(event, Sought::Link, jump, note, effects);
        }
    }

    /// `Msg::NoDirectMessage`: the question while `target` is waited for;
    /// the status when nothing is, so a key typed before the answer never
    /// answers it; nothing while another `:join` is waited for.
    pub(super) fn no_direct_message(&mut self, target: &str, user: UserId) {
        if self.take_wait_for(target).is_some() {
            self.confirm = Some(Confirm::CreateDm { user });
        } else if self.join_wait.is_none() {
            self.set_status(
                StatusKind::Info,
                "No direct message found; :join again to create one",
            );
        }
    }

    /// `Msg::NotJoined`: while the lookup of the link with `target` is
    /// waited for, the question `Join <room>? (y/n)`, `<room>` the pending
    /// invite's name when it is in `Msg::Invites`, else what the link
    /// names, and `y` joins the invite's room, else the link (see
    /// [`App::join_link`]). Nothing otherwise: a link opens nothing under a
    /// user who has moved on, a late answer to an earlier lookup never asks
    /// again during `y`'s join, and `:join` never asks.
    pub(super) fn not_joined(&mut self, target: &str, invite: Option<RoomId>) {
        let Some(JoinWait::Answer {
            link: Some(link), ..
        }) = self.join_wait.take_if(|wait| {
            matches!(
                wait,
                JoinWait::Answer {
                    target: waited,
                    link: Some(LinkOpen {
                        asked: Asked::Find,
                        ..
                    }),
                } if waited == target
            )
        })
        else {
            return;
        };
        let invited = invite
            .as_ref()
            .and_then(|room| self.invites.iter().find(|invite| invite.room == *room));
        let name = invited.map_or(link.name, |invite| invite.name.clone());
        let join = invite.map_or_else(|| target.to_owned(), |room| room.to_string());
        self.confirm = Some(Confirm::JoinRoom {
            name,
            join,
            event: link.event,
        });
    }

    /// Ends the wait and returns it when it is for the answer to `target`.
    fn take_wait_for(&mut self, target: &str) -> Option<JoinWait> {
        self.join_wait.take_if(
            |wait| matches!(wait, JoinWait::Answer { target: waited, .. } if waited == target),
        )
    }
}

/// The status while the adapter looks up the room or the user a link names.
fn looking_up(name: &str) -> String {
    format!("Looking up {name}…")
}

/// An alias (`#` and text with a `:`), a room ID (`!` and text), a user ID
/// (`@` and text with a `:`), a matrix.to link or a `matrix:` URI (the
/// scheme in any case), without whitespace; a link's prefix alone is none.
fn has_target_form(argument: &str) -> bool {
    if argument.contains(char::is_whitespace) {
        return false;
    }
    if let Some(rest) = argument.strip_prefix(['#', '@']) {
        return rest.contains(':');
    }
    if let Some(rest) = argument.strip_prefix('!') {
        return !rest.is_empty();
    }
    link::strip_matrix_scheme(argument)
        .or_else(|| argument.strip_prefix(link::MATRIX_TO))
        .is_some_and(|rest| !rest.is_empty())
}

/// The pending invite whose name matches `query` best, as `:open` matches
/// room names; an error when none does, or when another invite has the
/// same name.
fn invite_named<'a>(invites: &'a [Invite], query: &str) -> Result<&'a Invite, String> {
    let names: Vec<&str> = invites.iter().map(|invite| invite.name.as_str()).collect();
    let Some(&best) = fuzzy::rank(query, &names).first() else {
        return Err(format!("No pending invite matches \"{query}\""));
    };
    let invite = &invites[best];
    if shares_its_name(invites, invite) {
        return Err(format!(
            "More than one pending invite is named \"{}\"; <Tab> completes their room IDs",
            invite.name
        ));
    }
    Ok(invite)
}

/// Whether another pending invite has `invite`'s name.
fn shares_its_name(invites: &[Invite], invite: &Invite) -> bool {
    invites
        .iter()
        .any(|other| other.name == invite.name && other.room != invite.room)
}

/// `:join`'s completion of `typed`: the pending invites ranked by name, as
/// `join <name>`, or `join <room ID>` for an invite whose name another
/// invite shares.
pub(super) fn join_candidates(typed: &str, invites: &[Invite]) -> Vec<String> {
    let names: Vec<&str> = invites.iter().map(|invite| invite.name.as_str()).collect();
    fuzzy::rank(typed, &names)
        .into_iter()
        .map(|index| {
            let invite = &invites[index];
            if shares_its_name(invites, invite) {
                format!("join {}", invite.room)
            } else {
                format!("join {}", invite.name)
            }
        })
        .collect()
}
