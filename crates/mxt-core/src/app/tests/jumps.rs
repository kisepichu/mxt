//! The jump list (design, "Jump list").

use super::files::{gx, link, rich};
use super::threads::{at, located};
use super::timeline::{event, item, local, msg, status};
use super::*;
use crate::app::jumps::{AfterGone, Sought, WaitTarget};
use crate::mention::Member;
use crate::msg::{EventPlace, JoinedHow};
use crate::rich::Block;
use crate::room::BridgedChannel;
use crate::timeline::{ReplyPreview, TimelineDiff, TimelineEntry};

const A: &str = "!a:example.org";
const B: &str = "!b:example.org";
const C: &str = "!c:example.org";

/// `message <n>` for each `n`.
pub(super) fn msgs(ns: std::ops::RangeInclusive<u32>) -> Vec<TimelineEntry> {
    ns.map(msg).collect()
}
/// `message <n>`, a reply to `message <to>`.
fn reply(n: u32, to: u32) -> TimelineEntry {
    let mut entry = msg(n);
    if let TimelineEntry::Item(item) = &mut entry {
        item.reply = Some(ReplyPreview {
            event: event(to),
            sender_name: None,
            body: None,
        });
    }
    entry
}
pub(super) fn load(app: &mut App, room: &str, entries: Vec<TimelineEntry>) -> Vec<Effect> {
    app.update(Msg::Timeline {
        timeline: main_of(room),
        diffs: vec![TimelineDiff::Reset(entries)],
    })
}
fn start_loaded(app: &mut App, room: &str) -> Vec<Effect> {
    app.update(Msg::PaginationDone {
        timeline: main_of(room),
        reached_start: true,
    })
}
fn paginate(room: &str) -> Effect {
    Effect::Matrix(MatrixEffect::PaginateBackwards(main_of(room)))
}
/// `!c` open with `message 1` to `message <n>`, the cursor following the
/// newest.
fn opened_with(n: u32) -> App {
    let mut app = app();
    keys(&mut app, "<CR>");
    load(&mut app, C, msgs(1..=n));
    app
}
/// The text of the message under the timeline cursor.
pub(super) fn cursor_body(app: &App) -> Option<String> {
    match &app.timeline()[app.timeline_cursor()?] {
        TimelineEntry::Item(item) => Some(item.content.plain_text()),
        _ => None,
    }
}
pub(super) fn body(n: u32) -> Option<String> {
    Some(format!("message {n}"))
}
fn open_room(app: &App) -> &str {
    app.open_room().map_or("", RoomId::as_str)
}
/// The entries `!a` alone, message 4 of `!c` and `!b` alone, and the jump
/// back to the second from `!b`: `!c` open, its message 4 not loaded yet.
fn waiting_for_message_4() -> App {
    let mut app = app();
    keys(&mut app, ":open a:ex<CR>:open c:ex<CR>");
    load(&mut app, C, msgs(1..=5));
    keys(&mut app, "k:open b:ex<CR><C-o>");
    assert_eq!(open_room(&app), C);
    assert_eq!(status(&app), Some("Loading older messages…"));
    app
}
/// `!c`'s start loads without message 4; the grace period's timer.
fn start_loaded_without_message_4(app: &mut App) -> TimerId {
    load(app, C, vec![msg(1), msg(2), msg(3), msg(5)]);
    last_timer(&start_loaded(app, C))
}

#[test]
fn back_and_forward_go_between_rooms_and_load_their_messages() {
    let mut app = opened_with(5);
    keys(&mut app, "kk");
    // `<CR>` in the room list opens `!b`: a jump from message 3 of `!c`.
    keys(&mut app, "<C-w>hj<CR>");
    assert_eq!(open_room(&app), B);
    load(&mut app, B, msgs(11..=13));
    keys(&mut app, "k");

    // `!c` opens anew, so its message loads first.
    assert_eq!(
        no_timers(keys(&mut app, "<C-o>")),
        vec![
            Effect::Matrix(MatrixEffect::UnsubscribeTimeline(id(B))),
            Effect::Matrix(MatrixEffect::SubscribeTimeline(id(C))),
            paginate(C),
        ]
    );
    assert_eq!(app.focus(), Focus::Timeline);
    assert_eq!(status(&app), Some("Loading older messages…"));
    load(&mut app, C, msgs(1..=5));
    assert_eq!(cursor_body(&app), body(3));
    assert!(!app.timeline_follows());
    assert_eq!(status(&app), None);

    // `jump.back` from the newest position added it: forward returns there.
    keys(&mut app, "<Tab>");
    load(&mut app, B, msgs(11..=13));
    assert_eq!((open_room(&app), cursor_body(&app)), (B, body(12)));
    keys(&mut app, "<Tab>");
    assert_eq!(status(&app), Some("No newer jump"));
    assert_eq!((open_room(&app), cursor_body(&app)), (B, body(12)));
}

#[test]
fn every_way_of_opening_another_room_records_a_jump() {
    let mut app = app();
    keys(&mut app, "<CR>");
    // The topmost unread room other than the open `!c`.
    keys(&mut app, "]u");
    assert_eq!(open_room(&app), A);
    keys(&mut app, ":open b:ex<CR>");
    assert_eq!(open_room(&app), B);
    keys(&mut app, "<Space><Space>c:ex<CR>");
    assert_eq!(open_room(&app), C);
    // Opening the open room again is no jump.
    keys(&mut app, "<C-w>hgg<CR>");
    for room in [B, A, C] {
        keys(&mut app, "<C-o>");
        assert_eq!(open_room(&app), room);
        assert_eq!(status(&app), None);
    }
    keys(&mut app, "<C-o>");
    assert_eq!(status(&app), Some("No older jump"));
    assert_eq!(open_room(&app), C);
}

#[test]
fn join_records_a_jump_whether_its_room_opens_at_once_or_on_the_answer() {
    // A room ID of a listed room opens at once.
    let mut app = opened_with(3);
    keys(&mut app, ":join !b:example.org<CR>");
    assert_eq!(open_room(&app), B);
    keys(&mut app, "<C-o>");
    load(&mut app, C, msgs(1..=3));
    assert_eq!((open_room(&app), cursor_body(&app)), (C, body(3)));
    // The answered room opens without a key of its own, through the same
    // place.
    keys(&mut app, "k:join #a:example.org<CR>");
    app.update(Msg::Joined {
        target: "#a:example.org".into(),
        room: id(A),
        how: JoinedHow::Joined,
    });
    assert_eq!(open_room(&app), A);
    keys(&mut app, "<C-o>");
    load(&mut app, C, msgs(1..=3));
    assert_eq!((open_room(&app), cursor_body(&app)), (C, body(2)));
}

#[test]
fn gg_g_searches_and_gd_record_jumps_and_line_moves_do_not() {
    let mut app = app();
    keys(&mut app, "<CR>");
    let mut entries = msgs(1..=20);
    entries.push(reply(21, 8));
    load(&mut app, C, entries);
    // From 21 to 1, then to 6 without a jump.
    keys(&mut app, "gg5j<C-u>j");
    assert_eq!(cursor_body(&app), body(6));
    keys(&mut app, "/message 12<CR>");
    keys(&mut app, "G");
    keys(&mut app, "gd");
    assert_eq!(cursor_body(&app), body(8));
    keys(&mut app, "N");
    assert_eq!(cursor_body(&app), body(12));
    for n in [8, 21, 12, 6, 21] {
        keys(&mut app, "<C-o>");
        assert_eq!(cursor_body(&app), body(n));
    }
    keys(&mut app, "<C-o>");
    assert_eq!(status(&app), Some("No older jump"));
    assert_eq!(cursor_body(&app), body(21));
    for n in [6, 12, 21, 8, 12] {
        keys(&mut app, "<Tab>");
        assert_eq!(cursor_body(&app), body(n));
    }
    keys(&mut app, "<Tab>");
    assert_eq!(status(&app), Some("No newer jump"));
}

#[test]
fn a_jump_inside_a_direct_message_the_person_never_joined_does_not_repeat_its_note() {
    let mut app = app();
    app.update(Msg::RoomUpserted(invited_bot(
        room(C, 30, 0),
        Some("2026-03-01"),
    )));
    keys(&mut app, "<CR>");
    assert_eq!(status(&app), Some(NEVER_JOINED));
    load(&mut app, C, msgs(1..=5));
    // From 5 to 1, and back.
    keys(&mut app, "gg");
    keys(&mut app, "<C-o>");
    assert_eq!(cursor_body(&app), body(5));
    assert_eq!(status(&app), None);
}

/// `!b` as a direct message whose other person never joined.
fn with_never_joined_b() -> App {
    let mut app = app();
    app.update(Msg::RoomUpserted(invited_bot(
        room(B, 20, 0),
        Some("2026-03-01"),
    )));
    app
}

#[test]
fn a_jump_into_a_direct_message_the_person_never_joined_says_so() {
    // An entry without an event: `!b` was left before any message loaded.
    let mut app = with_never_joined_b();
    keys(&mut app, ":open b:ex<CR>:open a:ex<CR><C-o>");
    assert_eq!(open_room(&app), B);
    assert_eq!(app.status().unwrap().kind, StatusKind::Info);
    assert_eq!(status(&app), Some(NEVER_JOINED));
}

#[test]
fn the_never_joined_note_comes_back_once_a_jumps_message_loads() {
    let mut app = with_never_joined_b();
    keys(&mut app, ":open b:ex<CR>");
    load(&mut app, B, msgs(1..=5));
    // An entry on message 4, which the new timeline has to load.
    keys(&mut app, "k:open a:ex<CR><C-o>");
    assert_eq!(open_room(&app), B);
    assert_eq!(status(&app), Some("Loading older messages…"));
    load(&mut app, B, msgs(1..=5));
    assert_eq!(cursor_body(&app), body(4));
    assert_eq!(app.status().unwrap().kind, StatusKind::Info);
    assert_eq!(status(&app), Some(NEVER_JOINED));
}

#[test]
fn a_jump_after_going_back_drops_the_newer_entries() {
    let mut app = opened_with(10);
    // Entries from 10, 1 and 10; the cursor on 1.
    keys(&mut app, "ggGgg");
    keys(&mut app, "<C-o><C-o>");
    assert_eq!(cursor_body(&app), body(1));
    // A jump from 6 drops the entries after the 1.
    keys(&mut app, "5jG");
    for n in [6, 1, 10] {
        keys(&mut app, "<C-o>");
        assert_eq!(cursor_body(&app), body(n));
    }
    keys(&mut app, "<C-o>");
    assert_eq!(status(&app), Some("No older jump"));
    for n in [1, 6, 10] {
        keys(&mut app, "<Tab>");
        assert_eq!(cursor_body(&app), body(n));
    }
    keys(&mut app, "<Tab>");
    assert_eq!(status(&app), Some("No newer jump"));
}

#[test]
fn a_position_equal_to_the_newest_entry_is_not_added_again() {
    let mut app = opened_with(10);
    // Both from message 10, and so is the current position `<C-o>` adds.
    keys(&mut app, "GG");
    keys(&mut app, "<C-o>");
    assert_eq!(status(&app), Some("No older jump"));
    keys(&mut app, "ggG");
    for n in [1, 10] {
        keys(&mut app, "<C-o>");
        assert_eq!(cursor_body(&app), body(n));
    }
    keys(&mut app, "<C-o>");
    assert_eq!(status(&app), Some("No older jump"));
}

#[test]
fn the_list_keeps_the_newest_100_entries() {
    let mut app = opened_with(10);
    // 150 entries, from 10 and 1 in turn.
    for _ in 0..75 {
        keys(&mut app, "ggG");
    }
    // The current position, added by the first `<C-o>`, is one of the 100.
    for step in 1..=99 {
        keys(&mut app, "<C-o>");
        assert_eq!(status(&app), None, "step {step}");
    }
    keys(&mut app, "<C-o>");
    assert_eq!(status(&app), Some("No older jump"));
}

#[test]
fn a_room_left_is_skipped_and_the_status_line_says_so() {
    let mut app = app();
    keys(&mut app, "<CR>:open a:ex<CR>:open b:ex<CR>");
    app.update(Msg::RoomRemoved(id(A)));
    keys(&mut app, "<C-o>");
    assert_eq!(open_room(&app), C);
    assert_eq!(status(&app), Some("Skipped a jump to a room you left"));
    keys(&mut app, "<Tab>");
    assert_eq!(open_room(&app), B);
    assert_eq!(status(&app), Some("Skipped a jump to a room you left"));
    // Nothing moves when every older entry is skipped.
    app.update(Msg::RoomRemoved(id(C)));
    keys(&mut app, "<C-o>");
    assert_eq!(
        status(&app),
        Some("Skipped 2 jumps to rooms you left; no older jump")
    );
    assert_eq!(open_room(&app), B);
}

#[test]
fn a_message_gone_from_its_loaded_room_is_skipped() {
    let mut app = opened_with(10);
    start_loaded(&mut app, C);
    // Entries from 10, 4 and 6.
    keys(&mut app, "gg3jgg5jG");
    app.update(Msg::Timeline {
        timeline: main_of(C),
        diffs: vec![TimelineDiff::Remove(5)],
    });
    keys(&mut app, "<C-o>");
    assert_eq!(cursor_body(&app), body(4));
    assert_eq!(
        status(&app),
        Some("Skipped a jump to a message that is gone")
    );
}

#[test]
fn a_message_not_there_once_its_rooms_start_loads_is_skipped() {
    let mut app = opened_with(5);
    keys(&mut app, "k");
    keys(&mut app, ":open b:ex<CR>");
    load(&mut app, B, msgs(11..=13));
    keys(&mut app, "k");
    keys(&mut app, ":open a:ex<CR><C-o>");
    assert_eq!(open_room(&app), B);
    assert_eq!(status(&app), Some("Loading older messages…"));
    // Message 12 is not there when `!b`'s start is loaded.
    load(&mut app, B, vec![msg(11), msg(13)]);
    let grace = last_timer(&start_loaded(&mut app, B));
    // Its page's diffs may still come during the grace period.
    assert_eq!(open_room(&app), B);
    assert_eq!(status(&app), Some("Loading older messages…"));
    let fx = app.update(Msg::Timeout { id: grace });
    assert_eq!(open_room(&app), C);
    assert!(fx.contains(&paginate(C)), "{fx:?}");
    assert_eq!(
        status(&app),
        Some("Skipped a jump to a message that is gone; loading older messages…")
    );
    load(&mut app, C, msgs(1..=5));
    assert_eq!(cursor_body(&app), body(4));
    assert_eq!(
        status(&app),
        Some("Skipped a jump to a message that is gone")
    );
}

#[test]
fn with_no_entry_left_after_a_gone_message_its_room_stays_open() {
    let mut app = opened_with(5);
    keys(&mut app, "k");
    keys(&mut app, ":open b:ex<CR><C-o>");
    load(&mut app, C, msgs(1..=3));
    let grace = last_timer(&start_loaded(&mut app, C));
    app.update(Msg::Timeout { id: grace });
    assert_eq!(
        status(&app),
        Some("Skipped a jump to a message that is gone; no older jump")
    );
    assert_eq!(open_room(&app), C);
    assert!(app.timeline_follows());
}

#[test]
fn a_message_whose_page_comes_after_the_start_is_reported_still_gets_the_cursor() {
    let mut app = opened_with(5);
    keys(&mut app, "kkk:open b:ex<CR><C-o>");
    load(&mut app, C, msgs(3..=5));
    // The SDK may report the room's start before the diffs of its last page.
    let grace = last_timer(&start_loaded(&mut app, C));
    assert_eq!(open_room(&app), C);
    assert_eq!(status(&app), Some("Loading older messages…"));
    // A change without the message looks again and keeps the grace period.
    let fx = app.update(Msg::Timeline {
        timeline: main_of(C),
        diffs: vec![TimelineDiff::PushBack(msg(6))],
    });
    assert_eq!(no_timers(fx.clone()), fx);
    assert_eq!(status(&app), Some("Loading older messages…"));
    app.update(Msg::Timeline {
        timeline: main_of(C),
        diffs: vec![
            TimelineDiff::PushFront(msg(2)),
            TimelineDiff::PushFront(msg(1)),
        ],
    });
    assert_eq!((open_room(&app), cursor_body(&app)), (C, body(2)));
    assert_eq!(status(&app), None);
    // The grace period ended with the wait.
    assert_eq!(app.update(Msg::Timeout { id: grace }), vec![]);
    assert_eq!((open_room(&app), cursor_body(&app)), (C, body(2)));
    assert_eq!(status(&app), None);
}

#[test]
fn a_key_or_a_failed_load_ends_the_wait_for_a_message() {
    let mut app = opened_with(5);
    keys(&mut app, "k");
    keys(&mut app, ":open b:ex<CR><C-o>j");
    load(&mut app, C, msgs(1..=5));
    assert!(app.timeline_follows());
    assert_eq!(cursor_body(&app), body(5));

    keys(&mut app, "k:open b:ex<CR><C-o>");
    app.update(Msg::PaginationFailed {
        timeline: main_of(C),
        error: "offline".into(),
    });
    load(&mut app, C, msgs(1..=5));
    assert!(app.timeline_follows());
}

#[test]
fn a_paste_or_losing_the_room_ends_the_wait_and_its_grace_period() {
    // A paste while older messages load.
    let mut app = waiting_for_message_4();
    app.update(Msg::Paste {
        text: "x".into(),
        editor: None,
    });
    load(&mut app, C, msgs(1..=5));
    assert!(app.timeline_follows());

    // A paste during the grace period: no skip on to `!a` afterwards.
    let mut app = waiting_for_message_4();
    let grace = start_loaded_without_message_4(&mut app);
    app.update(Msg::Paste {
        text: "x".into(),
        editor: None,
    });
    assert_eq!(app.update(Msg::Timeout { id: grace }), vec![]);
    assert_eq!(open_room(&app), C);

    // `!c` removed during the grace period.
    let mut app = waiting_for_message_4();
    let grace = start_loaded_without_message_4(&mut app);
    app.update(Msg::RoomRemoved(id(C)));
    assert_eq!(app.update(Msg::Timeout { id: grace }), vec![]);
    assert_eq!(open_room(&app), "");
}

#[test]
fn losing_the_room_during_a_skipped_jumps_wait_takes_its_status_off() {
    let mut app = opened_with(5);
    keys(&mut app, "k:open a:ex<CR>:open b:ex<CR>");
    app.update(Msg::RoomRemoved(id(A)));
    keys(&mut app, "<C-o>");
    assert_eq!(open_room(&app), C);
    assert_eq!(
        status(&app),
        Some("Skipped a jump to a room you left; loading older messages…")
    );
    app.update(Msg::RoomRemoved(id(C)));
    assert_eq!(open_room(&app), "");
    assert_eq!(status(&app), None);
}

/// The time the waits below look for.
const T: u64 = 1_000_000;

/// `message <n>`, sent at `ms`.
fn sent(n: u32, ms: u64) -> TimelineEntry {
    at(ms, msg(n))
}
/// `!c` open with `entries`, then a wait for the first remote item sent at
/// [`T`], as a link to a bridged Discord message waits; its effects.
fn wait_for_time(entries: Vec<TimelineEntry>) -> (App, Vec<Effect>) {
    let mut app = app();
    keys(&mut app, "<CR>");
    load(&mut app, C, entries);
    let mut effects = Vec::new();
    let target = WaitTarget::Time(Timestamp::from_millis(T));
    app.place_or_wait(
        target,
        AfterGone::NotLoaded(Sought::Link),
        false,
        &mut effects,
    );
    (app, effects)
}
/// Whether the status line says, as an error, that the linked message is
/// not loaded.
fn says_not_loaded(app: &App) -> bool {
    app.status()
        == Some(&StatusMessage {
            kind: StatusKind::Error,
            text: "The linked message is not loaded".into(),
        })
}

#[test]
fn a_time_wait_takes_the_first_message_sent_at_its_time() {
    // The parts of one message, after an older message.
    let entries = vec![sent(1, T - 1), sent(2, T), sent(3, T), sent(4, T)];
    let (app, _) = wait_for_time(entries);
    assert_eq!(cursor_body(&app), body(2));
    assert_eq!(status(&app), None);

    // A page boundary between the parts: the oldest item, sent at the
    // time, does not settle it.
    let (mut app, _) = wait_for_time(vec![sent(3, T), sent(4, T), sent(5, T + 5)]);
    assert_eq!(status(&app), Some("Loading older messages…"));
    assert_eq!(cursor_body(&app), body(5));
    app.update(Msg::Timeline {
        timeline: main_of(C),
        diffs: vec![
            TimelineDiff::PushFront(sent(2, T)),
            TimelineDiff::PushFront(sent(1, T - 5)),
        ],
    });
    assert_eq!(cursor_body(&app), body(2));
    assert_eq!(status(&app), None);
}

#[test]
fn a_time_wait_without_a_message_at_its_time_ends_at_once() {
    // An older message and newer ones, enough that none loads for the
    // cursor: no page loads for the wait either.
    let mut entries = vec![sent(1, T - 5)];
    entries.extend((2..=13).map(|n| sent(n, T + 5)));
    let (app, effects) = wait_for_time(entries);
    assert_eq!(effects, vec![]);
    assert!(says_not_loaded(&app));
    assert_eq!(cursor_body(&app), body(13));

    // A local echo at the time never matches.
    let echo = at(T, item(local("t1"), "mine"));
    let (app, _) = wait_for_time(vec![sent(1, T - 5), echo, sent(2, T + 5)]);
    assert!(says_not_loaded(&app));
    // Nor does an older one settle the wait.
    let echo = at(T - 5, item(local("t1"), "mine"));
    let (app, _) = wait_for_time(vec![echo, sent(1, T), sent(2, T + 5)]);
    assert_eq!(status(&app), Some("Loading older messages…"));
}

#[test]
fn a_time_wait_ends_when_a_page_brings_an_older_message_and_none_at_its_time() {
    // Newer messages only, enough that none loads for the cursor: a page
    // loads for the wait.
    let entries = (3..=14).map(|n| sent(n, T + 5)).collect();
    let (mut app, effects) = wait_for_time(entries);
    assert_eq!(effects, vec![paginate(C)]);
    assert_eq!(status(&app), Some("Loading older messages…"));
    app.update(Msg::Timeline {
        timeline: main_of(C),
        diffs: vec![
            TimelineDiff::PushFront(sent(2, T + 1)),
            TimelineDiff::PushFront(sent(1, T - 5)),
        ],
    });
    assert!(says_not_loaded(&app));
    assert_eq!(cursor_body(&app), body(14));
    // The wait is over: the page's end loads no other, nor says it again.
    let done = app.update(Msg::PaginationDone {
        timeline: main_of(C),
        reached_start: false,
    });
    assert_eq!(done, vec![]);
    let said = app
        .status_history
        .iter()
        .filter(|message| message.text == "The linked message is not loaded");
    assert_eq!(said.count(), 1);
}

#[test]
fn a_time_wait_whose_start_loads_takes_a_message_at_its_time_after_the_grace_period() {
    // Newer messages only: none.
    let (mut app, _) = wait_for_time(vec![sent(1, T + 5), sent(2, T + 6)]);
    let grace = last_timer(&start_loaded(&mut app, C));
    assert_eq!(status(&app), Some("Loading older messages…"));
    app.update(Msg::Timeout { id: grace });
    assert!(says_not_loaded(&app));
    assert_eq!(cursor_body(&app), body(2));

    // Messages at the time and none older: the first of them.
    let (mut app, _) = wait_for_time(vec![sent(1, T), sent(2, T), sent(3, T + 5)]);
    let grace = last_timer(&start_loaded(&mut app, C));
    assert_eq!(cursor_body(&app), body(3));
    app.update(Msg::Timeout { id: grace });
    assert_eq!(cursor_body(&app), body(1));
    assert_eq!(status(&app), None);
}

#[test]
fn a_key_ends_a_time_wait() {
    let (mut app, _) = wait_for_time(vec![sent(3, T), sent(4, T + 5)]);
    keys(&mut app, "j");
    app.update(Msg::Timeline {
        timeline: main_of(C),
        diffs: vec![
            TimelineDiff::PushFront(sent(2, T)),
            TimelineDiff::PushFront(sent(1, T - 5)),
        ],
    });
    assert!(app.timeline_follows());
    assert_eq!(cursor_body(&app), body(4));
}

/// `message <n>`, whose only link, with the text `message <n>`, goes to
/// `url`.
fn linking(n: u32, url: &str) -> TimelineEntry {
    let text = format!("message {n}");
    rich(n, vec![Block::Paragraph(vec![link(&text, url)])])
}
/// `!c` open with `entries`, the cursor following the newest.
fn opened_on(entries: Vec<TimelineEntry>) -> App {
    let mut app = app();
    keys(&mut app, "<CR>");
    load(&mut app, C, entries);
    app
}
/// `<C-o>` goes back to message 3 of `!c`, the link's, after loading
/// `!c`'s `entries` when it opens anew, and a second `<C-o>` finds no
/// older jump.
fn back_to_the_link(app: &mut App, entries: Option<Vec<TimelineEntry>>) {
    keys(app, "<C-o>");
    if let Some(entries) = entries {
        load(app, C, entries);
    }
    assert_eq!((open_room(app), cursor_body(app)), (C, body(3)));
    keys(app, "<C-o>");
    assert_eq!(status(app), Some("No older jump"));
}

#[test]
fn a_link_to_a_message_of_another_room_is_one_jump() {
    let entries = || {
        let url = "https://matrix.to/#/!b:example.org/$5:example.org";
        vec![msg(1), msg(2), linking(3, url)]
    };
    let mut app = opened_on(entries());
    gx(&mut app);
    load(&mut app, B, msgs(4..=6));
    app.update(located(B, 5, EventPlace::Main));
    assert_eq!((open_room(&app), cursor_body(&app)), (B, body(5)));
    back_to_the_link(&mut app, Some(entries()));
}

#[test]
fn a_link_to_a_message_of_the_open_room_is_one_jump() {
    let url = "https://matrix.to/#/!c:example.org/$1:example.org";
    let mut app = opened_on(vec![msg(1), msg(2), linking(3, url)]);
    assert_eq!(gx(&mut app), vec![]);
    assert_eq!(cursor_body(&app), body(1));
    back_to_the_link(&mut app, None);
}

#[test]
fn an_alias_link_to_a_message_of_the_open_room_is_one_jump() {
    let url = "https://matrix.to/#/#c:example.org/$1:example.org";
    let mut app = opened_on(vec![msg(1), msg(2), linking(3, url)]);
    assert_eq!(
        gx(&mut app),
        vec![Effect::Matrix(MatrixEffect::FindRoom {
            target: url.into()
        })]
    );
    // A message that arrives during the lookup moves the cursor, which
    // follows the newest message, but not the jump.
    app.update(Msg::Timeline {
        timeline: main_of(C),
        diffs: vec![TimelineDiff::PushBack(msg(4))],
    });
    assert_eq!(cursor_body(&app), body(4));
    app.update(Msg::Joined {
        target: url.into(),
        room: id(C),
        how: JoinedHow::Already,
    });
    assert_eq!(cursor_body(&app), body(1));
    back_to_the_link(&mut app, None);
}

#[test]
fn a_link_from_a_thread_to_the_main_timeline_is_one_jump() {
    let thread = TimelineId {
        room: id(C),
        thread: Some(event(2)),
    };
    let thread_entries = || {
        let url = "https://matrix.to/#/!c:example.org/$1:example.org";
        vec![msg(2), linking(10, url)]
    };
    let reset_thread = |app: &mut App| {
        app.update(Msg::Timeline {
            timeline: thread.clone(),
            diffs: vec![TimelineDiff::Reset(thread_entries())],
        })
    };
    // `t` on message 2 records the first jump.
    let mut app = opened_on(msgs(1..=3));
    keys(&mut app, "kt");
    reset_thread(&mut app);
    assert_eq!(
        gx(&mut app),
        vec![Effect::Matrix(MatrixEffect::UnsubscribeThread {
            room: id(C),
            root: event(2),
        })]
    );
    assert_eq!(app.shown_timeline(), Some(main_of(C)));
    assert_eq!(cursor_body(&app), body(1));
    // Back into the thread to the link's message, then to `t`'s jump.
    keys(&mut app, "<C-o>");
    reset_thread(&mut app);
    assert_eq!(app.shown_timeline(), Some(thread.clone()));
    assert_eq!(cursor_body(&app), body(10));
    keys(&mut app, "<C-o>");
    assert_eq!(app.shown_timeline(), Some(main_of(C)));
    assert_eq!(cursor_body(&app), body(2));
}

#[test]
fn the_room_a_link_joins_after_y_is_one_jump() {
    let url = "https://matrix.to/#/#new:example.org/$5:example.org";
    let entries = || vec![msg(1), msg(2), linking(3, url)];
    let mut app = opened_on(entries());
    gx(&mut app);
    app.update(Msg::NotJoined {
        target: url.into(),
        invite: None,
    });
    keys(&mut app, "y");
    app.update(Msg::Joined {
        target: url.into(),
        room: id("!new:example.org"),
        how: JoinedHow::Joined,
    });
    app.update(Msg::RoomUpserted(room("!new:example.org", 40, 0)));
    load(&mut app, "!new:example.org", msgs(4..=6));
    app.update(located("!new:example.org", 5, EventPlace::Main));
    assert_eq!(
        (open_room(&app), cursor_body(&app)),
        ("!new:example.org", body(5))
    );
    back_to_the_link(&mut app, Some(entries()));
}

/// The time of the Discord message that [`DISCORD_LINK`] names.
const DISCORD_T: u64 = 1_462_015_105_796;
const DISCORD_LINK: &str =
    "https://discord.com/channels/81384788765712384/222079895583457280/175928847299117063";
/// `room`, read and last active at `at`, bridging the channel of
/// [`DISCORD_LINK`].
fn bridging(app: &mut App, room_id: &str, at: u64) {
    let mut summary = room(room_id, at, 0);
    summary.bridged = vec![BridgedChannel {
        protocol: "discordgo".into(),
        network: Some("81384788765712384".into()),
        channel: "222079895583457280".into(),
    }];
    app.update(Msg::RoomUpserted(summary));
}

#[test]
fn a_discord_link_is_one_jump_unless_its_message_is_absent_from_the_open_room() {
    // Another room.
    let entries = || vec![msg(1), msg(2), linking(3, DISCORD_LINK)];
    let mut app = opened_on(entries());
    bridging(&mut app, B, 20);
    gx(&mut app);
    let page = (4..=6).map(|n| at(DISCORD_T + u64::from(n) - 5, msg(n)));
    load(&mut app, B, page.collect());
    assert_eq!((open_room(&app), cursor_body(&app)), (B, body(5)));
    back_to_the_link(&mut app, Some(entries()));

    // The open room.
    let mut app = opened_on(vec![
        at(DISCORD_T - 1, msg(1)),
        at(DISCORD_T, msg(2)),
        at(DISCORD_T + 10, linking(3, DISCORD_LINK)),
    ]);
    bridging(&mut app, C, 30);
    assert_eq!(gx(&mut app), vec![]);
    assert_eq!(cursor_body(&app), body(2));
    back_to_the_link(&mut app, None);

    // Absent from the open room at once: no jump.
    let mut app = opened_on(vec![
        at(DISCORD_T - 5, msg(1)),
        at(DISCORD_T + 5, msg(2)),
        at(DISCORD_T + 10, linking(3, DISCORD_LINK)),
    ]);
    bridging(&mut app, C, 30);
    assert_eq!(gx(&mut app), vec![]);
    assert_eq!(status(&app), Some("The linked message is not loaded"));
    assert_eq!(cursor_body(&app), body(3));
    keys(&mut app, "<C-o>");
    assert_eq!(status(&app), Some("No older jump"));
}

#[test]
fn a_discord_link_from_a_thread_of_the_open_room_closes_it_unless_its_message_is_absent() {
    let thread = TimelineId {
        room: id(C),
        thread: Some(event(3)),
    };
    let reset_thread = |app: &mut App| {
        app.update(Msg::Timeline {
            timeline: thread.clone(),
            diffs: vec![TimelineDiff::Reset(vec![msg(3), linking(10, DISCORD_LINK)])],
        })
    };
    // `!c` open with `main` and bridging the link's channel, then `t` on
    // message 3, which records the first jump, and the cursor on the link
    // in the thread.
    let in_thread = |main: Vec<TimelineEntry>| {
        let mut app = opened_on(main);
        bridging(&mut app, C, 30);
        keys(&mut app, "t");
        reset_thread(&mut app);
        assert_eq!(cursor_body(&app), body(10));
        app
    };
    let shown = |app: &App| (app.shown_timeline(), cursor_body(app));
    let close = Effect::Matrix(MatrixEffect::UnsubscribeThread {
        room: id(C),
        root: event(3),
    });

    // At message 2 of the main timeline, loaded at once or once an older
    // message arrives: the thread closes, and the jump is the link's, in
    // the thread.
    let mut at_once = in_thread(vec![
        at(DISCORD_T - 1, msg(1)),
        at(DISCORD_T, msg(2)),
        at(DISCORD_T + 10, msg(3)),
    ]);
    assert_eq!(gx(&mut at_once), vec![close.clone()]);
    let mut loaded = in_thread(vec![at(DISCORD_T, msg(2)), at(DISCORD_T + 10, msg(3))]);
    // The short main timeline loads older messages already, so no other
    // page is asked for.
    assert_eq!(gx(&mut loaded), vec![close]);
    assert_eq!(status(&loaded), Some("Loading older messages…"));
    assert_eq!(shown(&loaded), (Some(main_of(C)), body(3)));
    loaded.update(Msg::Timeline {
        timeline: main_of(C),
        diffs: vec![TimelineDiff::PushFront(at(DISCORD_T - 1, msg(1)))],
    });
    for mut app in [at_once, loaded] {
        assert_eq!(shown(&app), (Some(main_of(C)), body(2)));
        keys(&mut app, "<C-o>");
        reset_thread(&mut app);
        assert_eq!(shown(&app), (Some(thread.clone()), body(10)));
        keys(&mut app, "<C-o>");
        assert_eq!(shown(&app), (Some(main_of(C)), body(3)));
        keys(&mut app, "<C-o>");
        assert_eq!(status(&app), Some("No older jump"));
    }

    // Absent from the main timeline at once: the thread stays, and
    // nothing is recorded, so off the link `<C-o>` goes to `t`'s jump.
    let mut app = in_thread(vec![
        at(DISCORD_T - 5, msg(1)),
        at(DISCORD_T + 5, msg(2)),
        at(DISCORD_T + 10, msg(3)),
    ]);
    assert_eq!(gx(&mut app), vec![]);
    assert_eq!(status(&app), Some("The linked message is not loaded"));
    assert_eq!(shown(&app), (Some(thread.clone()), body(10)));
    keys(&mut app, "k<C-o>");
    assert_eq!(shown(&app), (Some(main_of(C)), body(3)));
}

#[test]
fn a_message_that_arrives_before_the_answer_leaves_the_jump_on_the_link() {
    let url = "https://matrix.to/#/!c:example.org/$1:example.org";
    let mut app = opened_on(vec![msg(2), linking(3, url)]);
    assert!(app.timeline_follows());
    assert_eq!(
        gx(&mut app),
        vec![Effect::Matrix(MatrixEffect::LocateEvent {
            room: id(C),
            event: event(1),
        })]
    );
    // The cursor follows the message that arrives.
    app.update(Msg::Timeline {
        timeline: main_of(C),
        diffs: vec![TimelineDiff::PushBack(msg(4))],
    });
    assert_eq!(cursor_body(&app), body(4));
    app.update(located(C, 1, EventPlace::Main));
    app.update(Msg::Timeline {
        timeline: main_of(C),
        diffs: vec![TimelineDiff::PushFront(msg(1))],
    });
    assert_eq!(cursor_body(&app), body(1));
    keys(&mut app, "<C-o>");
    assert_eq!(cursor_body(&app), body(3));
}

#[test]
fn tab_and_ctrl_o_stay_with_the_tables_that_do_not_fall_back_to_normal() {
    let mut app = opened_with(3);
    // A jump to go back to, were `normal` consulted.
    keys(&mut app, ":open b:ex<CR>");
    load(&mut app, B, msgs(11..=12));
    // Each key is released to the editor on its own.
    let both: Vec<Effect> = seq("<Tab><C-o>")
        .keys()
        .iter()
        .map(|&key| Effect::Ui(UiEffect::ReplayKeys(vec![key])))
        .collect();

    // The composer's insert mode: both go to the editor.
    keys(&mut app, "i");
    assert_eq!(
        no_timers(keys_in(&mut app, "<Tab><C-o>", Some(EditorMode::Insert))),
        both.clone()
    );
    // The mention menu: `<Tab>` accepts, `<C-o>` goes to the editor.
    app.update(Msg::MembersLoaded {
        room: id(B),
        members: vec![Member {
            user: UserId::new("@alice:example.org"),
            display_name: Some("Alice".into()),
        }],
    });
    app.update(Msg::MentionQuery {
        timeline: main_of(B),
        query: Some("al".into()),
    });
    assert_eq!(
        no_timers(keys_in(&mut app, "<C-o>", Some(EditorMode::Insert))),
        vec![Effect::Ui(UiEffect::ReplayKeys(
            seq("<C-o>").keys().to_vec()
        ))]
    );
    assert_eq!(
        no_timers(keys_in(&mut app, "<Tab>", Some(EditorMode::Insert))),
        vec![Effect::Ui(UiEffect::ReplaceMentionToken {
            timeline: main_of(B),
            text: "@Alice".into(),
        })]
    );
    assert_eq!((open_room(&app), app.focus()), (B, Focus::Composer));
    keys_in(&mut app, "<Esc>", Some(EditorMode::Normal));

    // A picker: `<Tab>` selects the next item, `<C-o>` edits nothing.
    keys(&mut app, "<Space><Space><Tab><C-o>");
    assert_eq!(app.picker().map(|picker| picker.selected), Some(1));
    keys(&mut app, "<Esc>");
    // The command line: `<Tab>` completes, `<C-o>` edits nothing.
    keys(&mut app, ":op<Tab><C-o>");
    assert_eq!(
        app.command_line().map(|line| line.input.text()),
        Some("open ")
    );
    keys(&mut app, "<Esc>");
    // The message view: both go to its editor.
    keys(&mut app, "<CR>");
    assert_eq!(
        no_timers(keys_in(&mut app, "<Tab><C-o>", Some(EditorMode::Normal))),
        both
    );
    assert!(app.view_open());
    assert_eq!(open_room(&app), B);
}

#[test]
fn in_the_composers_normal_mode_ctrl_o_and_tab_jump() {
    let mut app = opened_with(3);
    keys(&mut app, ":open b:ex<CR>i");
    keys_in(&mut app, "<C-o>", Some(EditorMode::Normal));
    assert_eq!((open_room(&app), app.focus()), (C, Focus::Timeline));
    keys(&mut app, "i");
    keys_in(&mut app, "<Tab>", Some(EditorMode::Visual));
    assert_eq!((open_room(&app), app.focus()), (B, Focus::Timeline));
}
