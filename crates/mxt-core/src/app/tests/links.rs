//! Links that `gx` opens in mxt (design, "Links" and "Discord message
//! links" in "Files and images"). Each message is built as `html.rs`
//! builds it: a bare URL in plain text, an `Inline::Link` for an anchor
//! that stays a link (a web link, a link to an event), and an
//! `Inline::Mention` with its `url` for a pill to a room or a user.

use super::files::{gx, image, info, link, link_item, matrix, open_url, rich, text};
use super::jumps::{body, cursor_body, load, msgs};
use super::threads::{at, located};
use super::timeline::{event, msg, opened, paginate, reset, status};
use super::*;
use crate::msg::{EventPlace, JoinedHow};
use crate::rich::{Block, Inline, MentionTarget};
use crate::room::{BridgedChannel, Invite};
use crate::timeline::TimelineDiff;

const A: &str = "!a:example.org";
const B: &str = "!b:example.org";
const C: &str = "!c:example.org";
const NEW: &str = "!new:example.org";
const ALICE: &str = "@alice:example.org";
const LOADING: &str = "Loading older messages…";
const NOT_LOADED: &str = "The linked message is not loaded";
/// An alias pill's `href`, `via` included.
const MXT_URL: &str = "https://matrix.to/#/#mxt:example.org?via=other.org";
/// A link to message 5 of `!b`.
const TO_5_OF_B: &str = "https://matrix.to/#/!b:example.org/$5:example.org";
/// Discord's documented example IDs: a guild, a channel, and a message
/// whose snowflake's time is [`T`].
const GUILD: &str = "81384788765712384";
const CHANNEL: &str = "222079895583457280";
const MESSAGE: &str = "175928847299117063";
const T: u64 = 1_462_015_105_796;

/// `!c` open with one message, `inlines`, under the cursor.
fn on(inlines: Vec<Inline>) -> App {
    let mut app = opened();
    reset(&mut app, vec![rich(1, vec![Block::Paragraph(inlines)])]);
    app
}
fn room_pill(text: &str, room: &str, url: &str) -> Inline {
    Inline::Mention {
        text: text.into(),
        target: MentionTarget::Room(room.into()),
        url: url.into(),
        spoiler: false,
    }
}
/// `@Alice`, a pill to `https://matrix.to/#/@alice:example.org`.
fn alice() -> Inline {
    Inline::Mention {
        text: "@Alice".into(),
        target: MentionTarget::User(UserId::new(ALICE)),
        url: format!("https://matrix.to/#/{ALICE}"),
        spoiler: false,
    }
}
fn subscribe(room: &str) -> Effect {
    matrix(MatrixEffect::SubscribeTimeline(id(room)))
}
fn unsubscribe(room: &str) -> Effect {
    matrix(MatrixEffect::UnsubscribeTimeline(id(room)))
}
fn find(target: &str) -> Effect {
    matrix(MatrixEffect::FindRoom {
        target: target.into(),
    })
}
fn join(target: &str) -> Effect {
    matrix(MatrixEffect::Join {
        target: target.into(),
    })
}
fn locate(room: &str, n: u32) -> Effect {
    matrix(MatrixEffect::LocateEvent {
        room: id(room),
        event: event(n),
    })
}
fn joined(target: &str, room: &str, how: JoinedHow) -> Msg {
    Msg::Joined {
        target: target.into(),
        room: id(room),
        how,
    }
}
fn not_joined(target: &str, invite: Option<&str>) -> Msg {
    Msg::NotJoined {
        target: target.into(),
        invite: invite.map(id),
    }
}
/// The status, which must be an error.
fn error(app: &App) -> Option<&str> {
    assert_eq!(
        app.status().map(|status| status.kind),
        Some(StatusKind::Error)
    );
    status(app)
}
/// A link to [`MESSAGE`] in `channel` of `guild`.
fn discord(guild: &str, channel: &str) -> String {
    format!("https://discord.com/channels/{guild}/{channel}/{MESSAGE}")
}
fn bridge(protocol: &str, network: Option<&str>, channel: &str) -> BridgedChannel {
    BridgedChannel {
        protocol: protocol.into(),
        network: network.map(Into::into),
        channel: channel.into(),
    }
}
/// `room`, read and last active at `at`, bridged to `channels`.
fn bridged(app: &mut App, room_id: &str, at: u64, channels: Vec<BridgedChannel>) {
    let mut summary = room(room_id, at, 0);
    summary.bridged = channels;
    app.update(Msg::RoomUpserted(summary));
}

#[test]
fn gx_hands_every_other_link_to_the_opener() {
    let thread = "333333333333333333";
    for url in [
        "https://x.com/a".to_owned(),
        // ruma rejects the parameter, so an anchor with this `href` has no
        // link span; a bare URL does.
        "https://matrix.to/#/!room:example.org?action=join".to_owned(),
        // No listed room has the channel.
        discord(GUILD, "444444444444444444"),
        // `!b` has it under another protocol.
        discord(GUILD, "555555555555555555"),
        // A Discord thread's channel: mautrix-discord bridges its messages
        // into the parent channel's room, `!a`.
        discord(GUILD, thread),
        // A channel alone, even one that `!a` bridges.
        format!("https://discord.com/channels/{GUILD}/{CHANNEL}"),
    ] {
        let mut app = on(vec![text(&format!("see {url}"))]);
        bridged(
            &mut app,
            B,
            20,
            vec![bridge("discord", Some(GUILD), "555555555555555555")],
        );
        bridged(
            &mut app,
            A,
            10,
            vec![bridge("discordgo", Some(GUILD), CHANNEL)],
        );
        assert_eq!(gx(&mut app), vec![open_url(&url)], "{url}");
        assert_eq!(info(&app), Some(format!("Opening {url}").as_str()));
        assert_eq!(app.open_room(), Some(&id(C)));
    }
}

#[test]
fn a_link_that_is_not_offered_and_a_user_mention_alone_have_nothing_to_open() {
    for only in [
        link("mail", "mailto:alice@example.org"),
        // ruma reads it, mxt does not.
        room_pill(
            "#mxt",
            "#mxt:example.org",
            "matrix://example.org/r/mxt:example.org",
        ),
        alice(),
    ] {
        let mut app = on(vec![only.clone()]);
        assert_eq!(gx(&mut app), vec![], "{only:?}");
        assert_eq!(error(&app), Some("Nothing to open"));
    }
}

#[test]
fn a_mention_beside_a_link_leaves_the_link_alone_and_rooms_count_without_one() {
    // A user pill beside a bare URL: the URL at once.
    let mut app = on(vec![alice(), text(" see https://x.com")]);
    assert_eq!(gx(&mut app), vec![open_url("https://x.com")]);
    assert!(app.picker().is_none());

    // A room pill beside a link to an event: the event's room.
    let event_link = "matrix:roomid/b:example.org/e/5:example.org";
    let mut app = on(vec![
        room_pill("#mxt", "#mxt:example.org", "matrix:r/mxt:example.org"),
        text(" "),
        link("this", event_link),
    ]);
    assert_eq!(
        gx(&mut app),
        vec![unsubscribe(C), subscribe(B), locate(B, 5)]
    );
    assert!(app.picker().is_none());

    // That link beside a web link: both, in message order.
    let mut app = on(vec![
        link("this", event_link),
        text(" or "),
        link("that", "https://x.com"),
    ]);
    assert_eq!(gx(&mut app), vec![]);
    assert_eq!(
        app.picker().unwrap().items,
        [link_item(event_link), link_item("https://x.com")]
    );

    // Two room pills alone: both, in message order.
    let mxt = "https://matrix.to/#/#mxt:example.org";
    let other = "https://matrix.to/#/#other:example.org";
    let mut app = on(vec![
        room_pill("#mxt", "#mxt:example.org", mxt),
        text(" and "),
        room_pill("#other", "#other:example.org", other),
    ]);
    assert_eq!(gx(&mut app), vec![]);
    assert_eq!(
        app.picker().unwrap().items,
        [link_item(mxt), link_item(other)]
    );

    // A room pill beside a user pill or a `mailto:` anchor: the room alone.
    for beside in [alice(), link("mail", "mailto:alice@example.org")] {
        let mut app = on(vec![
            room_pill("#mxt", "#mxt:example.org", mxt),
            text(" "),
            beside.clone(),
        ]);
        assert_eq!(gx(&mut app), vec![find(mxt)], "{beside:?}");
        assert!(app.picker().is_none());
    }
}

#[test]
fn the_link_picker_opens_a_matrix_link_in_mxt() {
    let mut app = on(vec![
        link("this", TO_5_OF_B),
        text(" or "),
        link("that", "https://x.com"),
    ]);
    gx(&mut app);
    assert_eq!(
        no_timers(keys(&mut app, "<CR>")),
        vec![unsubscribe(C), subscribe(B), locate(B, 5)]
    );
    assert!(app.picker().is_none());
}

#[test]
fn a_link_to_a_listed_room_opens_it() {
    let url = "https://matrix.to/#/!b:example.org?via=example.org";
    let mut app = on(vec![room_pill("b", B, url)]);
    assert_eq!(gx(&mut app), vec![unsubscribe(C), subscribe(B)]);
    assert_eq!(app.open_room(), Some(&id(B)));
    assert_eq!(app.status(), None);
}

/// `!c` open on the link to message 5 of `!b`, then `gx`.
fn linked_to_5_of_b() -> App {
    let mut app = on(vec![link("this", TO_5_OF_B)]);
    // The new timeline is empty, so the lookup always comes first.
    assert_eq!(
        gx(&mut app),
        vec![unsubscribe(C), subscribe(B), locate(B, 5)]
    );
    assert_eq!(status(&app), Some(LOADING));
    app
}

#[test]
fn a_link_to_a_message_of_another_room_puts_the_cursor_on_it() {
    let mut app = linked_to_5_of_b();
    load(&mut app, B, msgs(3..=7));
    assert_eq!(app.update(located(B, 5, EventPlace::Main)), vec![]);
    assert_eq!(cursor_body(&app), body(5));
    assert!(!app.timeline_follows());
    assert_eq!(app.status(), None);
}

#[test]
fn a_linked_message_loads_until_it_arrives() {
    // Enough newer messages that none loads for the cursor.
    let mut app = linked_to_5_of_b();
    assert_eq!(load(&mut app, B, msgs(6..=17)), vec![]);
    assert_eq!(
        app.update(located(B, 5, EventPlace::Main)),
        vec![paginate(B)]
    );
    assert_eq!(status(&app), Some(LOADING));
    app.update(Msg::Timeline {
        timeline: main_of(B),
        diffs: vec![TimelineDiff::PushFront(msg(5))],
    });
    assert_eq!(cursor_body(&app), body(5));
    assert_eq!(app.status(), None);
}

#[test]
fn the_never_joined_note_comes_back_once_a_linked_message_loads() {
    let mut app = on(vec![link("this", TO_5_OF_B)]);
    app.update(Msg::RoomUpserted(invited_bot(
        room(B, 20, 0),
        Some("2026-03-01"),
    )));
    assert_eq!(
        gx(&mut app),
        vec![unsubscribe(C), subscribe(B), locate(B, 5)]
    );
    assert_eq!(status(&app), Some(LOADING));
    load(&mut app, B, msgs(6..=17));
    app.update(located(B, 5, EventPlace::Main));
    assert_eq!(status(&app), Some(LOADING));
    app.update(Msg::Timeline {
        timeline: main_of(B),
        diffs: vec![TimelineDiff::PushFront(msg(5))],
    });
    assert_eq!(cursor_body(&app), body(5));
    assert_eq!(app.status().unwrap().kind, StatusKind::Info);
    assert_eq!(status(&app), Some(NEVER_JOINED));
}

#[test]
fn a_linked_message_that_does_not_come_is_not_loaded() {
    // The start loads without it, and the grace period passes.
    let mut app = linked_to_5_of_b();
    load(&mut app, B, msgs(6..=17));
    app.update(located(B, 5, EventPlace::Main));
    let grace = last_timer(&app.update(Msg::PaginationDone {
        timeline: main_of(B),
        reached_start: true,
    }));
    assert_eq!(status(&app), Some(LOADING));
    app.update(Msg::Timeout { id: grace });
    assert_eq!(error(&app), Some(NOT_LOADED));
    assert_eq!(cursor_body(&app), body(17));

    // The homeserver does not give it: at once, loading nothing.
    let mut app = linked_to_5_of_b();
    load(&mut app, B, msgs(6..=17));
    assert_eq!(app.update(located(B, 5, EventPlace::Unknown)), vec![]);
    assert_eq!(error(&app), Some(NOT_LOADED));
    assert_eq!(cursor_body(&app), body(17));

    // Asking fails.
    let mut app = linked_to_5_of_b();
    let failed = app.update(Msg::LocateFailed {
        room: id(B),
        event: event(5),
        error: "the request failed".into(),
    });
    assert_eq!(failed, vec![]);
    assert_eq!(
        error(&app),
        Some("Could not look up the linked message: the request failed")
    );
}

#[test]
fn a_link_into_the_open_room_moves_only_for_a_message() {
    // Without one, only the timeline gets the focus: no effect, no jump.
    let mut app = on(vec![room_pill(
        "c",
        C,
        "https://matrix.to/#/!c:example.org",
    )]);
    assert_eq!(gx(&mut app), vec![]);
    assert_eq!(app.open_room(), Some(&id(C)));
    assert_eq!(app.focus(), Focus::Timeline);
    assert_eq!(app.status(), None);
    keys(&mut app, "<C-o>");
    assert_eq!(status(&app), Some("No older jump"));

    // A message in a thread of the open room opens that thread.
    let url = "https://matrix.to/#/!c:example.org/$5:example.org";
    let mut app = on(vec![link("this", url)]);
    assert_eq!(gx(&mut app), vec![locate(C, 5)]);
    let thread = TimelineId {
        room: id(C),
        thread: Some(event(2)),
    };
    assert_eq!(
        app.update(located(C, 5, EventPlace::Thread(event(2)))),
        vec![
            matrix(MatrixEffect::SubscribeThread {
                room: id(C),
                root: event(2),
            }),
            matrix(MatrixEffect::PaginateBackwards(thread.clone())),
        ]
    );
    assert_eq!(app.shown_timeline(), Some(thread));
}

/// `!c` open on the alias pill `#mxt`, then `gx`.
fn looked_up_mxt() -> App {
    let mut app = on(vec![room_pill("#mxt", "#mxt:example.org", MXT_URL)]);
    assert_eq!(gx(&mut app), vec![find(MXT_URL)]);
    assert_eq!(info(&app), Some("Looking up #mxt:example.org…"));
    app
}

#[test]
fn a_looked_up_room_you_are_in_opens() {
    let mut app = looked_up_mxt();
    assert_eq!(
        app.update(joined(MXT_URL, A, JoinedHow::Already)),
        vec![unsubscribe(C), subscribe(A)]
    );
    assert_eq!(app.open_room(), Some(&id(A)));
    // `Looking up …` is cleared.
    assert_eq!(app.status(), None);
}

#[test]
fn a_room_you_are_not_in_is_joined_only_after_y() {
    let mut app = looked_up_mxt();
    assert_eq!(app.update(not_joined(MXT_URL, None)), vec![]);
    assert_eq!(
        app.confirmation().as_deref(),
        Some("Join #mxt:example.org? (y/n)")
    );
    assert_eq!(app.mode_label(None), "CONFIRM");
    // Like the other question, not kept for `:messages`.
    assert!(
        app.status_history
            .iter()
            .all(|message| !message.text.starts_with("Join "))
    );
    // `y` joins the link as written, so its `via` servers reach `/join`.
    assert_eq!(keys(&mut app, "y"), vec![join(MXT_URL)]);
    assert_eq!(info(&app), Some("Joining…"));
    assert_eq!(app.update(joined(MXT_URL, NEW, JoinedHow::Joined)), vec![]);
    assert_eq!(
        app.update(Msg::RoomUpserted(room(NEW, 40, 0))),
        vec![unsubscribe(C), subscribe(NEW)]
    );
    assert_eq!(info(&app), Some("Joined new:example.org"));

    // Any other key cancels, and nothing is joined.
    for key in ["n", "<Esc>"] {
        let mut app = looked_up_mxt();
        app.update(not_joined(MXT_URL, None));
        assert_eq!(keys(&mut app, key), vec![], "{key}");
        assert_eq!(app.confirmation(), None);
        assert_eq!(app.mode_label(None), "NORMAL");
    }
}

#[test]
fn after_the_join_the_link_goes_to_its_message() {
    let url = "https://matrix.to/#/#mxt:example.org/$5:example.org";
    let mut app = on(vec![link("this", url)]);
    assert_eq!(gx(&mut app), vec![find(url)]);
    app.update(not_joined(url, None));
    assert_eq!(keys(&mut app, "y"), vec![join(url)]);
    app.update(joined(url, NEW, JoinedHow::Joined));
    assert_eq!(
        app.update(Msg::RoomUpserted(room(NEW, 40, 0))),
        vec![unsubscribe(C), subscribe(NEW), locate(NEW, 5)]
    );
    assert_eq!(status(&app), Some(LOADING));
}

#[test]
fn the_question_names_the_invite_or_what_the_link_names() {
    // A pending invite in `Msg::Invites`: its name, and `y` accepts it.
    let mut app = looked_up_mxt();
    app.update(Msg::Invites(vec![Invite {
        room: id("!c2:example.org"),
        name: "Carol".into(),
    }]));
    app.update(not_joined(MXT_URL, Some("!c2:example.org")));
    assert_eq!(app.confirmation().as_deref(), Some("Join Carol? (y/n)"));
    assert_eq!(keys(&mut app, "y"), vec![join("!c2:example.org")]);

    // A room ID that is not listed: the room ID.
    let url = "https://matrix.to/#/!x:example.org";
    let mut app = on(vec![room_pill("x", "!x:example.org", url)]);
    assert_eq!(gx(&mut app), vec![find(url)]);
    assert_eq!(info(&app), Some("Looking up !x:example.org…"));
    app.update(not_joined(url, None));
    assert_eq!(
        app.confirmation().as_deref(),
        Some("Join !x:example.org? (y/n)")
    );
}

#[test]
fn an_answer_after_a_key_asks_nothing_and_join_never_asks() {
    let mut app = looked_up_mxt();
    keys(&mut app, "k");
    assert_eq!(app.update(not_joined(MXT_URL, None)), vec![]);
    assert_eq!(app.confirmation(), None);
    // `:join` of the same link joins at once, and a late answer to the
    // lookup asks nothing.
    assert_eq!(
        keys(&mut app, &format!(":join {MXT_URL}<CR>")),
        vec![join(MXT_URL)]
    );
    app.update(not_joined(MXT_URL, None));
    assert_eq!(app.confirmation(), None);
    // The `:join`'s wait survives it: its answer opens the room.
    app.update(joined(MXT_URL, A, JoinedHow::Already));
    assert_eq!(app.open_room(), Some(&id(A)));
}

#[test]
fn a_late_answer_to_an_earlier_lookup_does_not_ask_again_during_the_join() {
    // `gx` again while the first lookup is slow: two lookups of the same
    // link are in flight, and the first answer asks.
    let mut app = looked_up_mxt();
    assert_eq!(gx(&mut app), vec![find(MXT_URL)]);
    app.update(not_joined(MXT_URL, None));
    assert_eq!(keys(&mut app, "y"), vec![join(MXT_URL)]);
    // The second answer arrives during the join, which waits for the
    // same link as written.
    assert_eq!(app.update(not_joined(MXT_URL, None)), vec![]);
    assert_eq!(app.confirmation(), None);
    assert_eq!(info(&app), Some("Joining…"));
    app.update(joined(MXT_URL, NEW, JoinedHow::Joined));
    assert_eq!(
        app.update(Msg::RoomUpserted(room(NEW, 40, 0))),
        vec![unsubscribe(C), subscribe(NEW)]
    );
    assert_eq!(app.open_room(), Some(&id(NEW)));
}

#[test]
fn a_written_out_user_link_opens_the_direct_message_path() {
    let url = "https://matrix.to/#/@alice:example.org";
    let mut app = on(vec![text(&format!("ask {url}"))]);
    assert_eq!(gx(&mut app), vec![find(url)]);
    assert_eq!(info(&app), Some("Looking up @alice:example.org…"));
    app.update(Msg::NoDirectMessage {
        target: url.into(),
        user: UserId::new(ALICE),
    });
    assert_eq!(
        app.confirmation().as_deref(),
        Some("Create a direct message with @alice:example.org? (y/n)")
    );
    assert_eq!(
        keys(&mut app, "y"),
        vec![matrix(MatrixEffect::CreateDm {
            user: UserId::new(ALICE),
        })]
    );

    // Their pending invite, not yet in `Msg::Invites`, is accepted only
    // after `y`.
    let mut app = on(vec![text(&format!("ask {url}"))]);
    gx(&mut app);
    app.update(not_joined(url, Some("!dm:example.org")));
    assert_eq!(
        app.confirmation().as_deref(),
        Some("Join @alice:example.org? (y/n)")
    );
    assert_eq!(keys(&mut app, "y"), vec![join("!dm:example.org")]);
}

#[test]
fn a_user_link_to_a_direct_message_the_person_never_joined_says_so() {
    let url = "https://matrix.to/#/@bot:example.org";
    let mut app = on(vec![text(&format!("ask {url}"))]);
    app.update(Msg::RoomUpserted(invited_bot(
        room(B, 20, 0),
        Some("2026-03-01"),
    )));
    assert_eq!(gx(&mut app), vec![find(url)]);
    assert_eq!(
        app.update(joined(url, B, JoinedHow::Already)),
        vec![unsubscribe(C), subscribe(B)]
    );
    assert_eq!(app.status().unwrap().kind, StatusKind::Info);
    assert_eq!(status(&app), Some(NEVER_JOINED));
}

#[test]
fn a_discord_link_opens_the_room_that_bridges_its_channel() {
    // The guild as network, the bridgev2 rewrite's `*<guild>`, or none.
    for network in [Some(GUILD), Some("*81384788765712384"), None] {
        let mut app = on(vec![text(&discord(GUILD, CHANNEL))]);
        bridged(&mut app, B, 20, vec![bridge("discordgo", network, CHANNEL)]);
        assert_eq!(
            gx(&mut app),
            vec![unsubscribe(C), subscribe(B), paginate(B)],
            "{network:?}"
        );
        assert_eq!(status(&app), Some(LOADING));
    }
    // `@me` finds a room whose channel has no network.
    let mut app = on(vec![text(&discord("@me", CHANNEL))]);
    bridged(&mut app, B, 20, vec![bridge("discordgo", None, CHANNEL)]);
    assert_eq!(
        gx(&mut app),
        vec![unsubscribe(C), subscribe(B), paginate(B)]
    );
}

#[test]
fn a_discord_link_puts_the_cursor_on_the_first_part_of_its_message() {
    let mut app = on(vec![text(&discord(GUILD, CHANNEL))]);
    bridged(
        &mut app,
        B,
        20,
        vec![bridge("discordgo", Some(GUILD), CHANNEL)],
    );
    gx(&mut app);
    // The text and two images of the message, after an older message.
    let parts = vec![
        at(T - 1, msg(1)),
        at(T, msg(2)),
        at(T, image(3)),
        at(T, image(4)),
    ];
    load(&mut app, B, parts);
    assert_eq!(cursor_body(&app), body(2));
    assert_eq!(app.status(), None);

    // Only an older and newer messages: not loaded, at once.
    let mut app = on(vec![text(&discord(GUILD, CHANNEL))]);
    bridged(
        &mut app,
        B,
        20,
        vec![bridge("discordgo", Some(GUILD), CHANNEL)],
    );
    gx(&mut app);
    let mut entries = vec![at(T - 5, msg(1))];
    entries.extend((2..=13).map(|n| at(T + 5, msg(n))));
    load(&mut app, B, entries);
    assert_eq!(error(&app), Some(NOT_LOADED));
    assert_eq!(cursor_body(&app), body(13));
    // The page in flight loads no other once it ends.
    let done = app.update(Msg::PaginationDone {
        timeline: main_of(B),
        reached_start: false,
    });
    assert_eq!(done, vec![]);
}

#[test]
fn among_rooms_with_the_channel_the_links_guild_comes_first_then_the_latest_activity() {
    let guild = bridge("discordgo", Some(GUILD), CHANNEL);
    let another = bridge("discordgo", Some("41771983423143937"), CHANNEL);
    let none = bridge("discordgo", None, CHANNEL);
    for (a, b, opens) in [
        // The guild, though the other room is active later.
        (guild.clone(), another.clone(), A),
        // The guild on both, or on neither: the latest activity.
        (guild.clone(), guild.clone(), B),
        (another.clone(), none.clone(), B),
    ] {
        let mut app = on(vec![text(&discord(GUILD, CHANNEL))]);
        bridged(&mut app, A, 10, vec![a.clone()]);
        bridged(&mut app, B, 20, vec![b.clone()]);
        gx(&mut app);
        assert_eq!(app.open_room(), Some(&id(opens)), "{a:?} {b:?}");
    }
}
