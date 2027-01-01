use super::*;
use crate::effect::ViewContent;
use crate::ids::{EventId, TxnId, UserId};
use crate::msg::EventPlace;
use crate::rich::{Block, Inline, RichText, Style};
use crate::timeline::{
    ItemRef, LinkImage, LinkPreview, MessageContent, ReactionGroup, ReplyPreview, TimelineDiff,
    TimelineEntry, TimelineItem,
};

pub(super) fn event(n: u32) -> EventId {
    EventId::new(format!("${n}:example.org"))
}
pub(super) fn remote(n: u32) -> ItemRef {
    ItemRef::Remote(event(n))
}
pub(super) fn local(txn: &str) -> ItemRef {
    ItemRef::Local(TxnId::new(txn))
}
pub(super) fn item(id: ItemRef, body: &str) -> TimelineEntry {
    TimelineEntry::Item(TimelineItem {
        id,
        sender: UserId::new("@alice:example.org"),
        sender_name: "Alice".into(),
        timestamp: Timestamp::from_millis(0),
        content: MessageContent::Text {
            body: body.into(),
            rich: RichText::plain(body),
        },
        reply: None,
        reactions: Vec::new(),
        edited: false,
        send_state: None,
        thread_summary: None,
        link_previews: Vec::new(),
    })
}
/// A remote message with the body `message <n>`.
pub(super) fn msg(n: u32) -> TimelineEntry {
    item(remote(n), &format!("message {n}"))
}
fn msgs(ns: std::ops::Range<u32>) -> Vec<TimelineEntry> {
    ns.map(msg).collect()
}
fn divider() -> TimelineEntry {
    TimelineEntry::DateDivider(Timestamp::from_millis(0))
}
/// The app with `!c` open and the timeline focused.
pub(super) fn opened() -> App {
    let mut app = app();
    keys(&mut app, "<CR>");
    app
}
fn diffs(app: &mut App, diffs: Vec<TimelineDiff>) -> Vec<Effect> {
    app.update(Msg::Timeline {
        timeline: main_of("!c:example.org"),
        diffs,
    })
}
pub(super) fn reset(app: &mut App, entries: Vec<TimelineEntry>) -> Vec<Effect> {
    diffs(app, vec![TimelineDiff::Reset(entries)])
}
pub(super) fn viewport(app: &mut App, first: usize, last: usize) -> Vec<Effect> {
    app.update(Msg::Viewport {
        pane: Pane::Timeline,
        first,
        last,
    })
}
pub(super) fn done(app: &mut App, reached_start: bool) -> Vec<Effect> {
    app.update(Msg::PaginationDone {
        timeline: main_of("!c:example.org"),
        reached_start,
    })
}
fn cursor_body(app: &App) -> String {
    match &app.timeline()[app.timeline_cursor().unwrap()] {
        TimelineEntry::Item(item) => item.content.plain_text(),
        other => panic!("cursor on {other:?}"),
    }
}
pub(super) fn paginate(room: &str) -> Effect {
    Effect::Matrix(MatrixEffect::PaginateBackwards(main_of(room)))
}
pub(super) fn receipt(room: &str, n: u32) -> Effect {
    Effect::Matrix(MatrixEffect::SendReceipt {
        room: id(room),
        event: event(n),
    })
}
pub(super) fn status(app: &App) -> Option<&str> {
    app.status().map(|status| status.text.as_str())
}

#[test]
fn the_cursor_follows_new_items() {
    let mut app = opened();
    assert!(app.timeline_follows());
    assert_eq!(app.timeline_cursor(), None);
    reset(&mut app, vec![divider(), msg(1), msg(2)]);
    assert_eq!(app.timeline_cursor(), Some(2));
    diffs(&mut app, vec![TimelineDiff::PushBack(msg(3))]);
    assert_eq!(cursor_body(&app), "message 3");
    diffs(
        &mut app,
        vec![TimelineDiff::Append(vec![
            TimelineEntry::ReadMarker,
            msg(4),
        ])],
    );
    assert_eq!(app.timeline_cursor(), Some(5));
    assert!(app.timeline_follows());
}

#[test]
fn k_leaves_follow_mode_and_stays_on_its_item() {
    let mut app = opened();
    reset(&mut app, msgs(1..4));
    keys(&mut app, "k");
    assert!(!app.timeline_follows());
    assert_eq!(cursor_body(&app), "message 2");
    diffs(&mut app, vec![TimelineDiff::PushBack(msg(4))]);
    assert_eq!(cursor_body(&app), "message 2");
    // Older items, as back pagination inserts them.
    diffs(
        &mut app,
        vec![
            TimelineDiff::PushFront(msg(0)),
            TimelineDiff::Insert(0, divider()),
        ],
    );
    assert_eq!(app.timeline_cursor(), Some(3));
    assert_eq!(cursor_body(&app), "message 2");
    // The item moves within a batch.
    diffs(
        &mut app,
        vec![TimelineDiff::Remove(3), TimelineDiff::PushBack(msg(2))],
    );
    assert_eq!(app.timeline_cursor(), Some(5));
}

/// The SDK replaces a local echo by removing it and inserting its remote
/// event after the last remote event, in one batch.
#[test]
fn the_cursor_stays_on_a_local_echo_replaced_by_its_remote_event() {
    let mut app = opened();
    reset(
        &mut app,
        vec![
            msg(1),
            item(local("t1"), "hello"),
            item(local("t2"), "later"),
        ],
    );
    keys(&mut app, "k");
    assert_eq!(cursor_body(&app), "hello");
    // Two echoes: the remote event takes the first one's index.
    diffs(
        &mut app,
        vec![
            TimelineDiff::Remove(1),
            TimelineDiff::Insert(1, item(remote(5), "hello")),
        ],
    );
    assert_eq!(app.timeline_cursor(), Some(1));
    assert_eq!(cursor_body(&app), "hello");
    assert!(!app.timeline_follows());
    // The cursor is on the remote event now.
    diffs(&mut app, vec![TimelineDiff::PushFront(divider())]);
    assert_eq!(app.timeline_cursor(), Some(2));
    assert_eq!(cursor_body(&app), "hello");
    // One echo, the last entry: the remote event is pushed back.
    keys(&mut app, "/later<CR>");
    assert_eq!(app.timeline_cursor(), Some(3));
    assert!(!app.timeline_follows());
    diffs(
        &mut app,
        vec![
            TimelineDiff::Remove(3),
            TimelineDiff::PushBack(item(remote(6), "later")),
        ],
    );
    assert_eq!(app.timeline_cursor(), Some(3));
    assert_eq!(cursor_body(&app), "later");
    assert!(!app.timeline_follows());
}

#[test]
fn when_its_item_disappears_the_cursor_moves_to_a_newer_item_or_follows() {
    let mut app = opened();
    reset(&mut app, msgs(1..5));
    keys(&mut app, "2k");
    assert_eq!(cursor_body(&app), "message 2");
    diffs(&mut app, vec![TimelineDiff::Remove(1)]);
    assert_eq!(cursor_body(&app), "message 3");
    // A reset that keeps the item keeps the cursor on it.
    reset(&mut app, vec![msg(0), divider(), msg(1), msg(3), msg(4)]);
    assert_eq!(app.timeline_cursor(), Some(3));
    assert!(!app.timeline_follows());
    diffs(&mut app, vec![TimelineDiff::Truncate(3)]);
    assert!(app.timeline_follows());
    assert_eq!(cursor_body(&app), "message 1");
}

#[test]
fn last_and_down_return_to_follow_mode() {
    let mut app = opened();
    reset(&mut app, msgs(1..5));
    keys(&mut app, "3k");
    assert_eq!(cursor_body(&app), "message 1");
    keys(&mut app, "G");
    assert!(app.timeline_follows());
    assert_eq!(cursor_body(&app), "message 4");
    keys(&mut app, "2kj");
    assert!(!app.timeline_follows());
    keys(&mut app, "j");
    assert!(app.timeline_follows());
    diffs(&mut app, vec![TimelineDiff::PushBack(msg(5))]);
    assert_eq!(cursor_body(&app), "message 5");
}

#[test]
fn dividers_the_read_marker_and_hidden_entries_are_skipped() {
    let mut app = opened();
    reset(
        &mut app,
        vec![
            divider(),
            msg(1),
            TimelineEntry::ReadMarker,
            TimelineEntry::Hidden,
            divider(),
            msg(2),
            TimelineEntry::Hidden,
        ],
    );
    assert_eq!(app.timeline_cursor(), Some(5));
    keys(&mut app, "k");
    assert_eq!(app.timeline_cursor(), Some(1));
    keys(&mut app, "j");
    assert_eq!(app.timeline_cursor(), Some(5));
    keys(&mut app, "gg");
    assert_eq!(app.timeline_cursor(), Some(1));
}

#[test]
fn cursor_keys_move_the_timeline_only_while_it_has_focus() {
    let mut app = opened();
    reset(&mut app, msgs(1..4));
    keys(&mut app, "<C-w>hj");
    assert_eq!(cursor_id(&app), "!b:example.org");
    assert!(app.timeline_follows());
    keys(&mut app, "<C-w>lk");
    assert_eq!(cursor_body(&app), "message 2");
    assert_eq!(cursor_id(&app), "!b:example.org");
}

#[test]
fn half_page_in_the_timeline_counts_the_visible_items() {
    let mut app = opened();
    // Items at 1, 3, 4, 6, 7, 8, 9.
    reset(
        &mut app,
        vec![
            divider(),
            msg(1),
            divider(),
            msg(2),
            msg(3),
            divider(),
            msg(4),
            msg(5),
            msg(6),
            msg(7),
        ],
    );
    // Six entries, four of them items: a half page is two items.
    viewport(&mut app, 2, 7);
    keys(&mut app, "<C-u>");
    assert_eq!(cursor_body(&app), "message 5");
    keys(&mut app, "<C-d>");
    assert!(app.timeline_follows());
}

#[test]
fn pagination_is_requested_near_the_oldest_item_once_while_in_flight() {
    let mut app = opened();
    assert_eq!(reset(&mut app, msgs(0..30)), vec![]);
    // Eleven older items.
    assert_eq!(keys(&mut app, "18k"), vec![]);
    assert_eq!(keys(&mut app, "k"), vec![paginate("!c:example.org")]);
    assert_eq!(keys(&mut app, "k"), vec![]);
    let older = (100..105)
        .map(|n| TimelineDiff::PushFront(msg(n)))
        .collect();
    assert_eq!(diffs(&mut app, older), vec![]);
    assert_eq!(cursor_body(&app), "message 9");
    // Fourteen older items now.
    assert_eq!(done(&mut app, false), vec![]);
    assert_eq!(keys(&mut app, "4k"), vec![paginate("!c:example.org")]);
    assert_eq!(done(&mut app, true), vec![]);
    assert_eq!(no_timers(keys(&mut app, "kgg")), vec![]);
    assert_eq!(
        diffs(&mut app, vec![TimelineDiff::PushBack(msg(30))]),
        vec![]
    );
}

#[test]
fn a_short_timeline_keeps_paginating_until_the_start() {
    let mut app = opened();
    // Nothing to show yet, so the room's history is loaded.
    assert_eq!(reset(&mut app, vec![]), vec![paginate("!c:example.org")]);
    let state = TimelineDiff::PushFront(TimelineEntry::Hidden);
    assert_eq!(diffs(&mut app, vec![state]), vec![]);
    assert_eq!(done(&mut app, false), vec![paginate("!c:example.org")]);
    let older = msgs(0..3)
        .into_iter()
        .map(TimelineDiff::PushFront)
        .collect();
    assert_eq!(diffs(&mut app, older), vec![]);
    assert_eq!(done(&mut app, true), vec![]);
    assert_eq!(keys(&mut app, "k"), vec![]);
    // A reset replaces the loaded history, which may then not reach the start.
    assert_eq!(
        reset(&mut app, msgs(5..8)),
        vec![paginate("!c:example.org")]
    );
}

#[test]
fn a_failed_pagination_shows_the_error_and_allows_a_new_request() {
    let mut app = opened();
    assert_eq!(
        reset(&mut app, msgs(0..3)),
        vec![paginate("!c:example.org")]
    );
    let fx = app.update(Msg::PaginationFailed {
        timeline: main_of("!c:example.org"),
        error: "request timed out".into(),
    });
    assert_eq!(fx, vec![]);
    assert_eq!(app.status().unwrap().kind, StatusKind::Error);
    assert!(status(&app).unwrap().contains("request timed out"));
    assert_eq!(keys(&mut app, "k"), vec![paginate("!c:example.org")]);
}

#[test]
fn the_receipt_is_requested_once_per_newest_remote_event() {
    let mut app = opened();
    // No viewport yet.
    assert_eq!(
        reset(&mut app, msgs(1..3)),
        vec![paginate("!c:example.org")]
    );
    assert_eq!(viewport(&mut app, 0, 1), vec![receipt("!c:example.org", 2)]);
    assert_eq!(
        app.rooms().get(&id("!c:example.org")).unwrap().unread,
        UnreadCounts::default()
    );
    assert_eq!(viewport(&mut app, 0, 1), vec![]);
    // A local echo is not visible yet, then has no event ID.
    let echo = TimelineDiff::PushBack(item(local("t1"), "mine"));
    assert_eq!(diffs(&mut app, vec![echo]), vec![]);
    assert_eq!(viewport(&mut app, 0, 2), vec![]);
    // The SDK replaces the echo by its remote event.
    let sent = vec![
        TimelineDiff::Remove(2),
        TimelineDiff::PushBack(item(remote(3), "mine")),
    ];
    assert_eq!(diffs(&mut app, sent), vec![receipt("!c:example.org", 3)]);
    // The newest item is not visible.
    app.update(Msg::RoomUpserted(room("!c:example.org", 30, 4)));
    assert_eq!(
        diffs(&mut app, vec![TimelineDiff::PushBack(msg(4))]),
        vec![]
    );
    // The terminal is not focused.
    assert_eq!(app.update(Msg::TerminalFocus(false)), vec![]);
    assert_eq!(viewport(&mut app, 1, 3), vec![]);
    assert_eq!(
        app.rooms()
            .get(&id("!c:example.org"))
            .unwrap()
            .unread
            .messages,
        4
    );
    assert_eq!(
        app.update(Msg::TerminalFocus(true)),
        vec![receipt("!c:example.org", 4)]
    );
    assert_eq!(
        app.rooms().get(&id("!c:example.org")).unwrap().unread,
        UnreadCounts::default()
    );
}

#[test]
fn message_view_opens_and_closes() {
    let mut app = opened();
    reset(&mut app, vec![item(remote(1), "first line\nsecond line")]);
    assert_eq!(
        keys(&mut app, "<CR>"),
        vec![Effect::Ui(UiEffect::OpenView(ViewContent::Text {
            text: "first line\nsecond line".into(),
            matches: Vec::new(),
            previews: Vec::new(),
            reactions: Vec::new(),
            reaction_images: Vec::new(),
        }))]
    );
    assert!(app.view_open());
    assert_eq!(app.mode_label(Some(EditorMode::Normal)), "VIEW NORMAL");
    // The status line tells why `q` types text instead of closing the view.
    assert_eq!(app.mode_label(Some(EditorMode::Insert)), "VIEW INSERT");
    assert_eq!(app.mode_label(Some(EditorMode::Visual)), "VIEW VISUAL");
    // Unbound keys go to the view's editor; in insert mode, every key does.
    assert_eq!(
        keys_in(&mut app, "j", Some(EditorMode::Normal)),
        vec![Effect::Ui(UiEffect::ReplayKeys(seq("j").keys().to_vec()))]
    );
    assert_eq!(
        keys_in(&mut app, "q", Some(EditorMode::Insert)),
        vec![Effect::Ui(UiEffect::ReplayKeys(seq("q").keys().to_vec()))]
    );
    // So does the character after `f` or `r`, `q` included.
    assert_eq!(
        keys_in(&mut app, "q", Some(EditorMode::AwaitingChar)),
        vec![Effect::Ui(UiEffect::ReplayKeys(seq("q").keys().to_vec()))]
    );
    assert!(app.view_open());
    assert_eq!(
        keys_in(&mut app, "q", Some(EditorMode::Normal)),
        vec![Effect::Ui(UiEffect::CloseView)]
    );
    assert!(!app.view_open());
    assert_eq!(app.mode_label(None), "NORMAL");
    assert_eq!(app.focus(), Focus::Timeline);
}

/// `entry`, an item, with `reactions` under it.
pub(super) fn reacted(entry: TimelineEntry, reactions: Vec<ReactionGroup>) -> TimelineEntry {
    with(entry, |item| item.reactions = reactions)
}

/// `group(key, senders)` with the senders' `names`, in their order.
fn named(key: &str, senders: &[&str], names: &[Option<&str>]) -> ReactionGroup {
    let mut group = group(key, senders);
    for (sender, name) in group.senders.iter_mut().zip(names) {
        sender.name = name.map(str::to_owned);
    }
    group
}

/// The reaction lines of the view `<CR>` opens, which is closed again.
fn view_reactions(app: &mut App) -> Vec<String> {
    let reactions = match keys(app, "<CR>").as_slice() {
        [
            Effect::Ui(UiEffect::OpenView(
                ViewContent::Text { reactions, .. } | ViewContent::Image { reactions, .. },
            )),
            ..,
        ] => reactions.clone(),
        other => panic!("{other:?}"),
    };
    keys_in(app, "q", Some(EditorMode::Normal));
    reactions
}

#[test]
fn the_message_view_lists_who_reacted_in_the_order_of_the_chips() {
    let mut app = opened();
    let thumbs = named("👍", &["@alice:example.org", ME], &[Some("Alice"), None]);
    let party = group("🎉", &["@bob:example.org"]);
    reset(
        &mut app,
        vec![reacted(item(remote(1), "hi"), vec![thumbs, party])],
    );
    assert_eq!(
        keys(&mut app, "<CR>"),
        vec![Effect::Ui(UiEffect::OpenView(ViewContent::Text {
            text: "hi".into(),
            matches: Vec::new(),
            previews: Vec::new(),
            reactions: vec!["👍 Alice, you".into(), "🎉 @bob:example.org".into()],
            reaction_images: Vec::new(),
        }))]
    );
}

#[test]
fn the_message_view_of_an_image_or_a_sticker_lists_who_reacted_too() {
    let mut app = opened();
    let with_content = |n: u32, content: MessageContent, reactions| {
        with(reacted(msg(n), reactions), |item| item.content = content)
    };
    let image = MessageContent::Image {
        name: "cat.png".into(),
        size: Some(2048),
        dimensions: Some((640, 480)),
    };
    let sticker = MessageContent::Sticker {
        body: "a happy cat".into(),
        dimensions: None,
    };
    reset(
        &mut app,
        vec![
            with_content(1, image, vec![group("👍", &[ME])]),
            with_content(2, sticker, vec![group("🎉", &["@bob:example.org"])]),
        ],
    );
    // The view, before the image's fetch.
    let open_view = |app: &mut App| keys(app, "<CR>").into_iter().next();
    assert_eq!(
        open_view(&mut app),
        Some(Effect::Ui(UiEffect::OpenView(ViewContent::Image {
            item: remote(2),
            name: "a happy cat".into(),
            size: None,
            dimensions: None,
            reactions: vec!["🎉 @bob:example.org".into()],
            reaction_images: Vec::new(),
        })))
    );
    keys_in(&mut app, "q", Some(EditorMode::Normal));
    keys(&mut app, "k");
    assert_eq!(
        open_view(&mut app),
        Some(Effect::Ui(UiEffect::OpenView(ViewContent::Image {
            item: remote(1),
            name: "cat.png".into(),
            size: Some(2048),
            dimensions: Some((640, 480)),
            reactions: vec!["👍 you".into()],
            reaction_images: Vec::new(),
        })))
    );
}

/// `entry`, an item, carrying two link previews: the first with a
/// description of two lines, the second with an image and no description.
fn with_link_previews(entry: TimelineEntry) -> TimelineEntry {
    with(entry, |item| {
        item.link_previews = vec![
            LinkPreview {
                url: "https://www.example.org/a".into(),
                title: Some("First".into()),
                description: Some("One\ntwo".into()),
                image: None,
            },
            LinkPreview {
                url: "https://www.example.org/b".into(),
                title: Some("Second".into()),
                description: None,
                image: Some(LinkImage {
                    url: "mxc://example.org/image".into(),
                    dimensions: None,
                }),
            },
        ];
    })
}

/// The content of the view `<CR>` opens, which is closed again.
fn view_content(app: &mut App) -> ViewContent {
    let content = match keys(app, "<CR>").as_slice() {
        [Effect::Ui(UiEffect::OpenView(content)), ..] => content.clone(),
        other => panic!("{other:?}"),
    };
    keys_in(app, "q", Some(EditorMode::Normal));
    content
}

#[test]
fn the_message_view_of_a_text_a_notice_or_an_emote_shows_its_link_previews() {
    let mut app = opened();
    let notice = with(msg(2), |item| {
        item.content = MessageContent::Notice(RichText::plain("a notice"));
    });
    let emote = with(msg(3), |item| {
        item.content = MessageContent::Emote(RichText::plain("waves"));
    });
    reset(
        &mut app,
        vec![
            with_link_previews(item(remote(1), "hello, see hello")),
            with_link_previews(notice),
            with_link_previews(emote),
        ],
    );
    let previews = || {
        vec![
            "First\nOne\ntwo\nhttps://www.example.org/a".to_owned(),
            "Second\nhttps://www.example.org/b".to_owned(),
        ]
    };
    let text = |text: &str, matches| ViewContent::Text {
        text: text.into(),
        matches,
        previews: previews(),
        reactions: Vec::new(),
        reaction_images: Vec::new(),
    };
    // The search's matches stay in the text.
    keys(&mut app, "/hello<CR>");
    assert_eq!(
        view_content(&mut app),
        text("hello, see hello", vec![0..5, 11..16])
    );
    keys(&mut app, "j");
    assert_eq!(view_content(&mut app), text("a notice", Vec::new()));
    keys(&mut app, "j");
    assert_eq!(view_content(&mut app), text("waves", Vec::new()));
}

#[test]
fn the_message_view_of_a_file_or_an_image_leaves_its_link_previews_out() {
    let mut app = opened();
    let file = with(msg(1), |item| {
        item.content = MessageContent::File {
            name: "notes.txt".into(),
            size: None,
            mime: None,
        };
    });
    let image = with(msg(2), |item| {
        item.content = MessageContent::Image {
            name: "cat.png".into(),
            size: None,
            dimensions: None,
        };
    });
    reset(
        &mut app,
        vec![with_link_previews(file), with_link_previews(image)],
    );
    assert_eq!(
        view_content(&mut app),
        ViewContent::Image {
            item: remote(2),
            name: "cat.png".into(),
            size: None,
            dimensions: None,
            reactions: Vec::new(),
            reaction_images: Vec::new(),
        }
    );
    keys(&mut app, "k");
    assert_eq!(
        view_content(&mut app),
        ViewContent::Text {
            text: "notes.txt".into(),
            matches: Vec::new(),
            previews: Vec::new(),
            reactions: Vec::new(),
            reaction_images: Vec::new(),
        }
    );
}

#[test]
fn the_message_view_writes_line_breaks_and_control_characters_in_names_and_keys_as_spaces() {
    let mut app = opened();
    let senders = ["@alice:example.org", ME, "@bob:example.org"];
    let thumbs = named("👍", &senders, &[Some("Al\nice"), None, Some("Bo\tb")]);
    let carol = Some("Ca\u{2028}r\u{2029}ol\r");
    let other = named("a\nb", &["@carol:example.org"], &[carol]);
    reset(&mut app, vec![reacted(msg(1), vec![thumbs, other])]);
    assert_eq!(
        view_reactions(&mut app),
        ["👍 Al ice, you, Bo b", "a b Ca r ol "]
    );
}

#[test]
fn escape_leaves_the_views_visual_mode_and_closes_the_view_in_normal_mode() {
    let mut app = opened();
    reset(&mut app, vec![msg(1)]);
    keys(&mut app, "<CR>");
    assert_eq!(
        keys_in(&mut app, "<Esc>", Some(EditorMode::Visual)),
        vec![Effect::Ui(UiEffect::ViewNormal)]
    );
    assert!(app.view_open());
    assert_eq!(
        keys_in(&mut app, "<Esc>", Some(EditorMode::Normal)),
        vec![Effect::Ui(UiEffect::CloseView)]
    );
    assert!(!app.view_open());
    // mxt has no macros: `q` closes the view in visual mode too.
    keys(&mut app, "<CR>");
    assert_eq!(
        keys_in(&mut app, "q", Some(EditorMode::Visual)),
        vec![Effect::Ui(UiEffect::CloseView)]
    );
    assert!(!app.view_open());
}

#[test]
fn a_user_binding_of_escape_in_the_view_wins_in_visual_mode() {
    let leave_twice = Binding::new(vec![Action::ViewLeave, Action::ViewLeave]).unwrap();
    let mut app = app_with(vec![
        // The behaviour before `view.leave`.
        (
            TableId::MessageView,
            seq("<Esc>"),
            Binding::single(Action::ViewClose),
        ),
        (TableId::MessageView, seq("<C-c>"), leave_twice),
    ]);
    keys(&mut app, "<CR>");
    reset(&mut app, vec![msg(1)]);
    keys(&mut app, "<CR>");
    assert_eq!(
        keys_in(&mut app, "<Esc>", Some(EditorMode::Visual)),
        vec![Effect::Ui(UiEffect::CloseView)]
    );
    // The second `view.leave` runs in the normal mode the first left.
    keys(&mut app, "<CR>");
    assert_eq!(
        keys_in(&mut app, "<C-c>", Some(EditorMode::Visual)),
        vec![
            Effect::Ui(UiEffect::ViewNormal),
            Effect::Ui(UiEffect::CloseView)
        ]
    );
    assert!(!app.view_open());
}

#[test]
fn keys_resolved_after_opening_a_view_from_the_composers_visual_mode_use_normal_mode() {
    // The tui opens the view's editor in normal mode. `<Esc>` ends the `K`
    // waiting for `KK` and is resolved afresh in `message_view`: in normal
    // mode `view.leave` closes the view, where in visual mode it would
    // leave the editor's visual mode.
    let mut app = app_with(vec![
        (
            TableId::Normal,
            seq("K"),
            Binding::single(Action::HelpKeymap),
        ),
        (TableId::Normal, seq("KK"), Binding::single(Action::Nop)),
    ]);
    keys(&mut app, "<CR>i");
    let effects = no_timers(keys_in(&mut app, "K<Esc>", Some(EditorMode::Visual)));
    assert!(
        matches!(
            effects.as_slice(),
            [
                Effect::Ui(UiEffect::OpenView(_)),
                Effect::Ui(UiEffect::CloseView)
            ]
        ),
        "{effects:?}"
    );
    assert!(!app.view_open());
}

#[test]
fn yy_yields_the_plain_text() {
    let mut app = opened();
    let bold = Style {
        bold: true,
        ..Style::default()
    };
    let mut entry = msg(1);
    if let TimelineEntry::Item(item) = &mut entry {
        item.content = MessageContent::Text {
            body: "hello **world**".into(),
            rich: RichText {
                blocks: vec![Block::Paragraph(vec![
                    Inline::Text {
                        text: "hello ".into(),
                        style: Style::default(),
                    },
                    Inline::Text {
                        text: "world".into(),
                        style: bold,
                    },
                ])],
            },
        };
    }
    reset(&mut app, vec![entry]);
    assert_eq!(
        no_timers(keys(&mut app, "yy")),
        vec![Effect::Ui(UiEffect::Yank("hello world".into()))]
    );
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

#[test]
fn gd_jumps_to_a_loaded_reply_target_and_reports_one_the_homeserver_does_not_give() {
    let mut app = opened();
    reset(&mut app, vec![msg(1), divider(), reply(2, 1), reply(3, 9)]);
    // Not in the timeline: the adapter says where it is, here nowhere the
    // timeline shows or the homeserver gives.
    assert_eq!(no_timers(keys(&mut app, "gd")), vec![locate(9)]);
    assert_eq!(status(&app), Some("Loading older messages…"));
    assert_eq!(app.update(located(9, EventPlace::Unknown)), vec![]);
    assert_eq!(
        app.status(),
        Some(&StatusMessage {
            kind: StatusKind::Error,
            text: "The replied-to message is not loaded".into(),
        })
    );
    assert_eq!(cursor_body(&app), "message 3");
    // No jump.
    keys(&mut app, "<C-o>");
    assert_eq!(status(&app), Some("No older jump"));
    keys(&mut app, "kgd");
    assert_eq!(app.timeline_cursor(), Some(0));
    assert!(!app.timeline_follows());
    keys(&mut app, "gd");
    assert_eq!(status(&app), Some("The message is not a reply"));
    assert_eq!(app.timeline_cursor(), Some(0));
}

/// `gd`'s question about `$<n>` in `!c`.
fn locate(n: u32) -> Effect {
    Effect::Matrix(MatrixEffect::LocateEvent {
        room: id("!c:example.org"),
        event: event(n),
    })
}
/// The answer to `gd`'s question about `$<n>` in `!c`.
fn located(n: u32, place: EventPlace) -> Msg {
    Msg::EventLocated {
        room: id("!c:example.org"),
        event: event(n),
        place,
    }
}
/// `!c` open with messages 10 to 21 and the newest, 22, a reply to message
/// 2, which is not loaded. The cursor follows the reply, with enough older
/// messages that no page loads for it.
fn replying_to_message_2() -> App {
    let mut app = opened();
    let mut entries = msgs(10..22);
    entries.push(reply(22, 2));
    assert_eq!(reset(&mut app, entries), vec![]);
    app
}
/// [`replying_to_message_2`], then `gd`, answered with `Main`: the first
/// page loads.
fn loading_message_2() -> App {
    let mut app = replying_to_message_2();
    keys(&mut app, "gd");
    assert_eq!(
        app.update(located(2, EventPlace::Main)),
        vec![paginate("!c:example.org")]
    );
    app
}
/// A page of older messages: `message <n>` for each `n`, put before the
/// entries.
fn page(app: &mut App, ns: std::ops::Range<u32>) -> Vec<Effect> {
    diffs(
        app,
        ns.rev().map(|n| TimelineDiff::PushFront(msg(n))).collect(),
    )
}

#[test]
fn gd_loads_older_messages_until_the_replied_to_message_arrives() {
    let mut app = replying_to_message_2();
    // The lookup first: no jump yet.
    assert_eq!(no_timers(keys(&mut app, "gd")), vec![locate(2)]);
    assert_eq!(status(&app), Some("Loading older messages…"));
    assert_eq!(
        app.update(located(2, EventPlace::Main)),
        vec![paginate("!c:example.org")]
    );
    assert_eq!(status(&app), Some("Loading older messages…"));
    // A page without the message: another.
    assert_eq!(page(&mut app, 5..10), vec![]);
    assert_eq!(done(&mut app, false), vec![paginate("!c:example.org")]);
    assert_eq!(cursor_body(&app), "message 22");
    // The next page has it.
    page(&mut app, 1..5);
    assert_eq!(cursor_body(&app), "message 2");
    assert_eq!(status(&app), None);
    // One jump, back to the reply.
    keys(&mut app, "<C-o>");
    assert_eq!(cursor_body(&app), "message 22");
    keys(&mut app, "<C-o>");
    assert_eq!(status(&app), Some("No older jump"));
    // `:messages` has the loading once.
    let loading = app
        .status_history
        .iter()
        .filter(|message| message.text == "Loading older messages…");
    assert_eq!(loading.count(), 1);
}

#[test]
fn a_key_a_paste_a_failed_page_or_losing_the_room_stops_gd_loading() {
    // A key between `gd` and the answer: the answer does nothing.
    let mut app = replying_to_message_2();
    keys(&mut app, "gdj");
    assert_eq!(app.update(located(2, EventPlace::Main)), vec![]);
    assert_eq!(cursor_body(&app), "message 22");
    assert_eq!(status(&app), None);

    // A key while loading: no further page, and the cursor stays.
    let mut app = loading_message_2();
    keys(&mut app, "j");
    assert_eq!(page(&mut app, 5..10), vec![]);
    assert_eq!(done(&mut app, false), vec![]);
    page(&mut app, 1..5);
    assert_eq!(cursor_body(&app), "message 22");

    // A paste likewise.
    let mut app = loading_message_2();
    app.update(Msg::Paste {
        text: "x".into(),
        editor: None,
    });
    assert_eq!(page(&mut app, 5..10), vec![]);
    assert_eq!(done(&mut app, false), vec![]);
    page(&mut app, 1..5);
    assert_eq!(cursor_body(&app), "message 22");

    // A failed page says why, and the message arriving later does not move
    // the cursor.
    let mut app = loading_message_2();
    app.update(Msg::PaginationFailed {
        timeline: main_of("!c:example.org"),
        error: "offline".into(),
    });
    assert_eq!(status(&app), Some("Could not load older messages: offline"));
    page(&mut app, 1..10);
    assert_eq!(cursor_body(&app), "message 22");

    // Opening another room.
    let mut app = loading_message_2();
    keys(&mut app, ":open a:ex<CR>");
    app.update(Msg::Timeline {
        timeline: main_of("!a:example.org"),
        diffs: vec![TimelineDiff::Reset(msgs(1..13))],
    });
    assert!(app.timeline_follows());
    assert_eq!(cursor_body(&app), "message 12");

    // Losing the open room, which takes the loading off the status line.
    let mut app = loading_message_2();
    app.update(Msg::RoomRemoved(id("!c:example.org")));
    assert_eq!(status(&app), None);
}

#[test]
fn gd_says_the_message_is_not_loaded_once_the_start_loads_without_it() {
    let mut app = loading_message_2();
    page(&mut app, 3..10);
    // The page's diffs may come after the start is reported.
    let grace = last_timer(&done(&mut app, true));
    assert_eq!(status(&app), Some("Loading older messages…"));
    app.update(Msg::Timeout { id: grace });
    assert_eq!(
        app.status(),
        Some(&StatusMessage {
            kind: StatusKind::Error,
            text: "The replied-to message is not loaded".into(),
        })
    );
    assert_eq!(cursor_body(&app), "message 22");

    // The message arriving during the grace period gets the cursor.
    let mut app = loading_message_2();
    page(&mut app, 3..10);
    let grace = last_timer(&done(&mut app, true));
    page(&mut app, 2..3);
    assert_eq!(cursor_body(&app), "message 2");
    assert_eq!(status(&app), None);
    assert_eq!(app.update(Msg::Timeout { id: grace }), vec![]);
    assert_eq!(cursor_body(&app), "message 2");
    assert_eq!(status(&app), None);
}

#[test]
fn gd_leaves_the_cursor_on_a_reply_that_is_not_the_newest_when_the_message_is_not_loaded() {
    // The reply, 21, with a newer message after it and enough older ones
    // that no page loads for the cursor.
    let mut app = opened();
    let mut entries = msgs(10..21);
    entries.push(reply(21, 2));
    entries.push(msg(22));
    assert_eq!(reset(&mut app, entries), vec![]);
    keys(&mut app, "k");
    keys(&mut app, "gd");
    assert_eq!(
        app.update(located(2, EventPlace::Main)),
        vec![paginate("!c:example.org")]
    );
    // The pages put older messages before it.
    page(&mut app, 5..10);
    assert_eq!(done(&mut app, false), vec![paginate("!c:example.org")]);
    page(&mut app, 3..5);
    assert_eq!(cursor_body(&app), "message 21");
    let grace = last_timer(&done(&mut app, true));
    app.update(Msg::Timeout { id: grace });
    assert_eq!(status(&app), Some("The replied-to message is not loaded"));
    assert!(!app.timeline_follows());
    assert_eq!(cursor_body(&app), "message 21");
}

#[test]
fn gd_records_the_position_taken_when_it_was_pressed_also_when_it_loads() {
    let mut app = replying_to_message_2();
    keys(&mut app, "gd");
    // A message arrives during the lookup, and the cursor follows it.
    diffs(&mut app, vec![TimelineDiff::PushBack(msg(23))]);
    assert_eq!(cursor_body(&app), "message 23");
    app.update(located(2, EventPlace::Main));
    page(&mut app, 1..10);
    assert_eq!(cursor_body(&app), "message 2");
    // Back to the reply, not to the message that arrived.
    keys(&mut app, "<C-o>");
    assert_eq!(cursor_body(&app), "message 22");
}

#[test]
fn message_actions_without_an_item_do_nothing() {
    let mut app = opened();
    reset(&mut app, vec![divider(), TimelineEntry::Hidden]);
    assert_eq!(no_timers(keys(&mut app, "<CR>yygdkjG")), vec![]);
    assert!(!app.view_open());
    assert_eq!(app.status(), None);
    assert_eq!(app.timeline_cursor(), None);
}

#[test]
fn timeline_search_wraps() {
    let mut app = opened();
    reset(
        &mut app,
        vec![
            item(remote(1), "an apple"),
            item(remote(2), "banana"),
            divider(),
            item(remote(3), "Apple pie"),
        ],
    );
    // From the newest item, wrapping to the oldest.
    keys(&mut app, "/APPLE<CR>");
    assert_eq!(cursor_body(&app), "an apple");
    assert!(!app.timeline_follows());
    keys(&mut app, "n");
    assert_eq!(cursor_body(&app), "Apple pie");
    keys(&mut app, "N");
    assert_eq!(cursor_body(&app), "an apple");
    keys(&mut app, "/cherry<CR>");
    assert_eq!(status(&app), Some("Pattern not found: cherry"));
    assert_eq!(cursor_body(&app), "an apple");
}

#[test]
fn messages_for_another_room_are_ignored() {
    let mut app = opened();
    let other = app.update(Msg::Timeline {
        timeline: main_of("!a:example.org"),
        diffs: vec![TimelineDiff::Reset(msgs(0..3))],
    });
    assert_eq!(other, vec![]);
    assert!(app.timeline().is_empty());
    assert_eq!(
        reset(&mut app, msgs(0..3)),
        vec![paginate("!c:example.org")]
    );
    app.update(Msg::PaginationFailed {
        timeline: main_of("!a:example.org"),
        error: "boom".into(),
    });
    // Applied, it would request the next page at once: the cursor is near
    // the oldest item.
    let fx = app.update(Msg::PaginationDone {
        timeline: main_of("!a:example.org"),
        reached_start: false,
    });
    assert_eq!(fx, vec![]);
    assert_eq!(app.status(), None);
    // Still in flight for `!c`, and its start is not reached.
    assert_eq!(keys(&mut app, "k"), vec![]);
    assert_eq!(done(&mut app, false), vec![paginate("!c:example.org")]);
}

#[test]
fn opening_another_room_resets_the_timeline() {
    let mut app = opened();
    reset(&mut app, msgs(1..3));
    keys(&mut app, "k");
    assert_eq!(viewport(&mut app, 0, 1), vec![receipt("!c:example.org", 2)]);
    keys(&mut app, "<C-w>hj<CR>");
    assert_eq!(app.open_room(), Some(&id("!b:example.org")));
    assert!(app.timeline().is_empty());
    assert_eq!(app.timeline_cursor(), None);
    assert!(app.timeline_follows());
    // Diffs and pagination of the previous room no longer count.
    assert_eq!(reset(&mut app, msgs(1..3)), vec![]);
    assert!(app.timeline().is_empty());
    keys(&mut app, "<C-w>hk<CR>");
    assert_eq!(app.open_room(), Some(&id("!c:example.org")));
    // A new request although the old one never finished, and a new receipt.
    assert_eq!(
        reset(&mut app, vec![msg(0), msg(1), divider(), msg(2)]),
        vec![paginate("!c:example.org")]
    );
    assert!(app.timeline_follows());
    assert_eq!(viewport(&mut app, 0, 3), vec![receipt("!c:example.org", 2)]);
}

#[test]
fn an_opened_room_gets_no_receipt_until_its_own_viewport_arrives() {
    let mut app = opened();
    reset(&mut app, msgs(1..3));
    assert_eq!(viewport(&mut app, 0, 1), vec![receipt("!c:example.org", 2)]);
    keys(&mut app, "<C-w>hj<CR>");
    assert_eq!(app.open_room(), Some(&id("!b:example.org")));
    // `!b`'s newest item is at an index that `!c`'s last viewport showed.
    let fx = app.update(Msg::Timeline {
        timeline: main_of("!b:example.org"),
        diffs: vec![TimelineDiff::Reset(msgs(5..7))],
    });
    assert_eq!(fx, vec![paginate("!b:example.org")]);
    assert_eq!(app.update(Msg::TerminalFocus(true)), vec![]);
    assert_eq!(viewport(&mut app, 0, 1), vec![receipt("!b:example.org", 6)]);
}

#[test]
fn removing_the_open_room_clears_the_timeline_and_closes_the_view() {
    let mut app = opened();
    reset(&mut app, msgs(1..3));
    keys(&mut app, "<CR>");
    assert!(app.view_open());
    let fx = app.update(Msg::RoomRemoved(id("!c:example.org")));
    assert!(fx.contains(&Effect::Ui(UiEffect::CloseView)));
    assert!(!app.view_open());
    assert_eq!(app.mode_label(None), "NORMAL");
    assert!(app.timeline().is_empty());
    assert_eq!(app.timeline_cursor(), None);
}
