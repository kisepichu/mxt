# Owner work K Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Three items of owner work K, decided by the supervisor on
2026-12-06 (K1 was the supervisor's own investigation, the background of
K3). K2: `:leave` (action `room.leave`) leaves the room under the room
list's cursor, or the open room, after `Leave <room>? (y/n)`. K3: the
direct message lookup keeps a room in `m.direct` whose other person was
invited and never joined, after the rooms where they joined, and
whenever such a room opens, by `:join @user`, from the room list or by
any other path, the status line says `<user> has not joined this room
(invited <date>)`, with `:leave` then `:join @user` as the way to a new
direct message (the supervisor's decision (c2), widened on 2026-12-06
at 19:50). K4:
link previews that a message carries (`com.beeper.linkpreviews`, which
mautrix-discord fills from Discord's link embeds, and MSC4095's
`m.url_previews`) show under the message, dim, with their images as
timeline previews, in full in the message view, behind `[ui.timeline]
link_previews = "on" | "off"`; mxt fetches no linked page and never uses
the homeserver's `preview_url`.

**Architecture:** K2 (slot a) adds `Action::RoomLeave`, the `:leave`
command, `Confirm::Leave` and `MatrixEffect::Leave { room }`, which the
adapter runs with `Room::leave`; success is seen as the room list's
`Msg::RoomRemoved`, which says `Left <room>` for the room the core noted
at `y`; failure is `EffectFailed`. K3 (slot a) gives `RoomSummary` an
`invitee: Option<Invitee>`, which the room list task fills from the
store (the room's one `m.direct` target, its membership `invite`, the
invite's local date formatted with jiff, which `mxt-matrix` then
depends on) and reads again as the membership changes; the core's
`open_at`, which every opening goes through, turns it into the status,
and the adapter's step 1 puts invited-only rooms last. `Msg::Joined`
does not change. K4 is three tasks. K4a (slot b) adds the core's `LinkPreview`
and `LinkImage`, with `host()`, `view_text()` and the shared
`timeline::one_line`. K4b (slot a) reads the previews from the raw event
in a new `mxt-matrix` module, adds `TimelineItem::link_previews`, keys
the timeline previews by `PreviewRef { item, part }` instead of
`ItemRef` across the three crates (so a link preview's image is a
preview), fetches those images, and adds the configuration key, which
the adapter obeys. K4c (slot b) draws the previews' rows and image
slots in the timeline, adds the preview blocks to the message view, and
writes the user documentation.

**Tech Stack:** Rust 2024; matrix-sdk, matrix-sdk-ui and matrix-sdk-base
0.19.1 (`Room::leave`, `Room::get_member_no_sync`,
`RoomMember::membership`, `SyncOrStrippedState::origin_server_ts`,
`EventTimelineItem::original_json` and `latest_edit_json`,
`MediaSource::Encrypted`), ruma 0.17.2 / ruma-common 0.20.2 /
ruma-events 0.35.2 (`Raw::get_field`, `EncryptedFile`, `MxcUri`), jiff
1.0.1 (`TimeZone::system`, `Timestamp::to_zoned_datetime`,
`fmt::strtime`), serde_json; matrix-sdk's
`MatrixMockServer` (`mock_room_leave`, `mock_sync`, the media mocks of
`adapter/tests/previews.rs`) and matrix-sdk-test's `EventFactory`
(`member(..).invited(..)`, `direct()`) for tests; mautrix-discord at
`0dd14c1`, mautrix-go at `6bc5698125c2` and `8078de5d275f`, and MSC4095
at `840a96c`, read only (the design cites the lines).

## Global Constraints

- The design is `docs/superpowers/specs/2026-11-18-mxt-design.md`. It
  describes the result of all five tasks and wins over this plan when
  they disagree. Sections per task: K2 "Domain model" (UI state),
  "Matrix adapter" ("Leaving a room"), "Modes" (`CONFIRM`), "Commands"
  (the table, the argument rules, the `:leave` paragraph), "Action
  registry" (`room.leave`), "Testing", "Risks" ("Leaving a room"); K3
  "Crates and the dependency rule" (jiff for `mxt-matrix`), "Domain
  model" (`RoomSummary`), "Matrix adapter" ("Room summaries"), "Joining
  rooms and direct messages" (step 1, the status after `Already`,
  "Direct messages the other person never joined"), "Testing", "Risks"
  ("Finding an existing direct message"); K4a "Domain model" (`TimelineItem`),
  "Terminal adapter and the composer" ("Link previews in the message
  view"), "Timeline" ("Link previews"); K4b "Domain model", "Matrix
  adapter" ("Link previews"), "Files and images" ("Link previews",
  "Images in the timeline", its "Several previews per item" and
  "Fetching"), "Configuration", "Testing"; K4c "Timeline" ("Link
  previews"), "Terminal adapter and the composer", "Files and images"
  ("Several previews per item"), "Testing", "Risks" ("Link previews").
- Library behaviour is checked in the registry sources
  (`~/.cargo/registry/src/*/`); the design gives file and line for each
  fact a task relies on, mautrix-discord's and mautrix-go's included.
- Everything in the repository is in English. Tests use made-up
  identifiers (`@alice:example.org`, `@bot:example.org`,
  `!dm:example.org`, `!room:example.org`, `$event:example.org`,
  `mxc://example.org/image`), never real ones.
- `mxt-core` keeps the design's dependency rule: `std` and small pure
  crates without I/O, not the SDK, `ruma`, an async runtime, a terminal
  library, `serde` or `toml`; it formats no local time. K3 adds
  `jiff.workspace = true` to `mxt-matrix`, a crate already in the tree
  for `mxt-tui`, so `Cargo.lock` gains one line (in `mxt-matrix`'s list)
  and no package; CI's Nix package workflow builds it (a `Cargo.toml`
  changed), and no task runs `nix build` locally. No other task adds a
  dependency or a feature: in particular, ruma's `unstable-msc4095` stays
  off (the design's "Link previews" in "Matrix adapter" says why).
- Each task is its own pull request and adds its own `CHANGELOG.md`
  lines (K4a and K4b have none: nothing a user sees changes until K4c),
  in Keep a Changelog's section order, under the `## [Unreleased]` above
  `## [0.1.8]` (0.1.8 is released, `main` `60389e5`). Each updates the
  user documentation (`docs/keys.md`,
  `docs/configuration.md`, `docs/terminal.md`, `README.md`) it changes.
  No release tag: merging is the orchestrator's, and no release is cut
  between K4b and K4c.
- Slots: worktree b builds only `-p mxt-core` and `-p mxt-tui`; a task
  that touches `mxt-matrix` or `mxt` runs in worktree a, which may build
  the workspace under the heavy-build lock. CI compiles everything for
  every pull request.
- Tests assert specific lines, statuses, effects or rows, not whole
  generated texts that keep growing (the default keymap, `:map`,
  `:help`).
- Nothing logs a preview's URL or text, a room name or a user ID:
  failures keep the adapters' brief texts (`Leaving the room failed:
  <reason>`), and a failed preview fetch logs its item at `debug`. The
  SDK logs a refused leave itself, `Failed to leave the room` at `error`
  in a span with the room ID (design, "Leaving a room"); a check that the
  log has no errors allows that line after a leave.
- Breaking changes (`docs/releasing.md`): none of the five tasks is
  breaking, each for the reason in its task. None renames or removes a
  configuration key, keymap table, action or command, none makes a
  configuration stop loading or gives a name another meaning, and none
  moves stored data. K2 adds an action and a command, K3 a status line,
  K4 a key (default `"on"`) and what it shows: `### Added` lines; K3's
  preference in step 1 is a `### Changed` line. The next release stays
  a patch release (0.1.9).

## Order and slots

```mermaid
flowchart LR
  K2["K2 :leave (a)"] --> K3["K3 the never-joined note (a)"]
  K3 -.-> K4b
  K4a["K4a preview types (b)"] --> K4b["K4b previews read, PreviewRef (a)"]
  K4b --> K4c["K4c previews drawn (b)"]
```

| Task | Slot | Crates | Runs in parallel with |
|---|---|---|---|
| K2: `:leave` | a | `mxt-core`, `mxt-matrix` | K4a |
| K3: the never-joined note | a | `mxt-core`, `mxt-matrix` (and `mxt-tui`'s tests) | K4a |
| K4b: previews read, `PreviewRef` | a | `mxt-core`, `mxt-matrix`, `mxt-tui`, `mxt` | nothing |
| K4a: link preview types | b | `mxt-core` | K2, K3 |
| K4c: link previews drawn | b | `mxt-core`, `mxt-tui` | nothing |

- Slot a starts with K2 (K3's documentation points to `:leave`), then
  K3, then K4b once K4a is merged. Slot b starts with K4a, which depends
  on nothing, and takes K4c once K4b is merged.
- Why the slots: K2 adds a `MatrixEffect` variant, which the adapter's
  `run_effects` matches exhaustively, so it needs slot a; K3 changes
  `RoomSummary`, which `mxt-matrix` builds, and the adapter's `rooms.rs`
  and `join.rs`. K4b changes
  `TimelineItem`, the preview messages and effects and the configuration,
  which `mxt-matrix`, `mxt-tui` and `mxt` construct or match. K4a adds
  new core types alone, and K4c changes `ViewContent` and the tui's
  drawing, which only the core and the tui adapter touch.
- Mechanical overlaps, which the second to merge resolves by merging
  `main` and keeping both: `app.rs` (K2, K4b, K4c), `app/rooms.rs` and
  `app/tests/room_actions.rs` (K2, K3), `effect.rs` (K2, K4b, K4c), core
  `timeline.rs` (K4a, K4b), `app/timeline.rs` (K4a, K4c), `adapter.rs`
  and `adapter/tests.rs` (K2, K4b), tui `timeline_view.rs` and
  `previews.rs` (K4b, K4c), tui `view.rs` (K3's test summaries, K4b,
  K4c), `docs/keys.md` (K2, K3, K4c), `docs/configuration.md` (K2, K4c)
  and `CHANGELOG.md` (K2, K3, K4c).

## Task K2: `:leave`

The owner's suggestion: a way to leave a room from mxt, which K3 also
needs, to get rid of an old direct message.

**Slot a. Crates:** `mxt-core`, `mxt-matrix`. First in slot a.
**Files:** `crates/mxt-core/src/action.rs`, `command.rs`, `effect.rs`,
`app.rs`, `app/rooms.rs`, `app/tests/room_actions.rs`;
`crates/mxt-matrix/src/adapter.rs`, `adapter/tests.rs`,
`adapter/tests/leave.rs` (new); `docs/keys.md`, `docs/configuration.md`,
`CHANGELOG.md`.
**Breaking:** no. A new action, command and effect; every configuration
loads as before, and no name changes meaning. `### Added`.

- [ ] `action.rs`: `Action::RoomLeave`, named `room.leave` in
  `from_spec`, in the name mapping and in the list of action names after
  `room.unmute`; it takes no argument, so an argument ignores the
  binding as for every action without arguments. Its doc comment points
  to the design's `:leave` paragraph.
- [ ] `command.rs`: `Command { name: "leave", argument: Argument::None,
  description: "Leave the room under the room list's cursor, or the open
  room", action: |_| Ok(Action::RoomLeave) }`, right after `join`.
- [ ] `effect.rs`: `MatrixEffect::Leave { room: RoomId }`, documented:
  leaves the room with the SDK's leave (design, "Leaving a room");
  nothing answers a success (the room list's `Msg::RoomRemoved`
  follows), a failure is `Msg::EffectFailed`.
- [ ] `app.rs`: `Confirm::Leave { room: RoomId, name: String }`, asking
  `Leave <name>? (y/n)`; `answer` runs `self.leave(room, name, effects)`
  for `y`. A field `leaving: Option<RoomId>`, documented: the room of the
  latest `y` to `Leave …?`, whose removal says `Left <room>`; a later `y`
  replaces it. `Action::RoomLeave` runs `ask_leave`.
- [ ] `app/rooms.rs`:
  - `ask_leave(&mut self)`: on `target_room()` (the room `room.mute`
    acts on), `Confirm::Leave` with the room's ID and `name.to_string()`;
    without one the status `No room` as an error, as `set_mute` does.
    `target_room`'s doc comment names `room.leave`.
  - `leave(&mut self, room, name, effects)`: when the room list no
    longer has `room` (`self.rooms.get(&room)` is `None`: removed while
    the question was shown), the status `No room` as an error, nothing
    sent and `leaving` unchanged (design, the `:leave` paragraph: the
    SDK's leave of a room already left sends nothing and answers
    success, so no removal would end the note); otherwise the status
    `Leaving <name>…`, `self.leaving = Some(room.clone())`, and
    `MatrixEffect::Leave { room }`.
  - `remove_room`: when the removed room is `self.leaving`, take it and,
    after the open room's reset, set the status `Left <name>` as info,
    the name from the summary `self.rooms.remove` returned. The doc
    comment says so.
- [ ] `adapter.rs`: the arm `Some(MatrixEffect::Leave { room })` spawns
  `reported(&to_core, "Leaving the room failed", …)` of
  `sdk_room(&client, &room)?.leave()`, the SDK error mapped as `join.rs`
  maps one (`without_url`, then `Error::from`). Its doc comment gives the
  design's references (`room/mod.rs:463-514`, `client.rs:569-592`).
- [ ] Tests, core (`app/tests/room_actions.rs`):
  - `:leave` with the room list focused asks `Leave <cursor room>?
    (y/n)` (`App::confirmation`) and sends nothing; from the timeline,
    the composer and a shown thread it asks about the open room; with no
    room open and the timeline focused it says `No room`, with no
    question; `:leave now` says `:leave takes no argument`.
  - `n`, `<Esc>` and `x` to the question send nothing and leave
    `CONFIRM`.
  - `y` sends `MatrixEffect::Leave { room }` and shows `Leaving <room>…`;
    then `RoomRemoved(room)` removes it and shows `Left <room>`. For the
    open room: `UnsubscribeTimeline`, no open room, an empty timeline,
    and a jump list entry of the room is skipped (`Skipped a jump to a
    room you left`). The
    removal of another room shows no `Left`; a `y` for a second room
    then the first room's removal shows nothing for the first;
    `EffectFailed { error: "Leaving the room failed: the request failed"
    }` shows that error, and a later removal of that room says `Left
    <room>`.
  - `Leave <room>? (y/n)` asked with the room list's cursor on a room
    that is not open, then that room's `RoomRemoved` (a kick, or a leave
    in another client), then `y`: `No room` as an error and no effect.
  - `command.rs`: `parse_command("leave")` is `Ok(Some(Action::
    RoomLeave))`; the completion test's list gains `:leave` after
    `:join`. `action.rs`: `Action::from_spec("room.leave", &[])` is
    `RoomLeave`, and with an argument the binding is ignored as for every
    action without arguments (the same `ActionError` as `room.mute`'s).
- [ ] Tests, adapter (`adapter/tests/leave.rs`, registered in
  `adapter/tests.rs` beside `join`), with a joined room synced in:
  - `Leave` sends one `POST …/rooms/{room}/leave` (`mock_room_leave()
    .ok(room)` with `.expect(1)`), the room's state is then `Left`, the
    client's `room_info_notable_update_receiver` (subscribed before)
    gets an update for the room, and nothing reaches the core: the
    `Core` harness only waits (`receive`), so the test adds a small
    helper over `from_adapter.try_recv()`, which finds the channel empty
    after the request.
  - A 403 `M_FORBIDDEN` (`.forbidden()`) leaves the room `Left` with no
    `EffectFailed` (the SDK takes it as left).
  - A 500 `M_UNKNOWN` (`ok_with_template`-style
    `respond_with(ResponseTemplate::new(500)…)`, the test client not
    retrying) answers `EffectFailed { error: "Leaving the room failed:
    the homeserver answered 500 M_UNKNOWN" }` and the room stays
    `Joined`.
  - An unknown room answers `Leaving the room failed: the room is not
    known to this client`.
  - The existing `a_left_room_is_joined_through_its_creators_server`
    covers `:join` of a left room's ID; no new join test.
- [ ] Docs:
  - `docs/keys.md`, the Commands table: `:leave` after `:join`: "Leaves
    the room under the cursor in the room list, otherwise the open room,
    after you answer `y` to `Leave <room>? (y/n)`. The room goes from
    the room list; if it was open, no room is open. The status line says
    `Leaving <room>…`, then `Left <room>`, or why it failed. In a direct
    message the other person stays, and `:join @name:server` no longer
    finds the room. A bridge may remove a room you leave
    (mautrix-discord does for a direct message, and for a channel no
    Matrix user is left in). You can join a room you left again with
    `:join` if it is public, or once you are invited again, which a
    private room and most direct messages need; a room that nobody is
    left in may not be joinable at all." The
    paragraph under the table: `:leave` takes no argument, and acts, like
    `:mute`, on the room under the room list's cursor when the room list
    has focus. The Modes table's `CONFIRM` row adds "`:leave` before it
    leaves a room". "Actions without a default key": `room.leave` |
    `:leave`.
  - `docs/configuration.md`, the Actions table: `room.leave` after
    `room.join`: "Leaves the room (the same room as `room.mark_read`)
    after you answer `y` to `Leave <room>? (y/n)`, as `:leave` does (see
    [Keys](keys.md#commands))."
- [ ] CHANGELOG `### Added`: "`:leave` (action `room.leave`, no default
  key) leaves the room under the room list's cursor, or the open room,
  after `Leave <room>? (y/n)`; the room goes from the room list. In a
  direct message the other person stays. A bridge may remove a room you
  leave. A room you left can be joined again with `:join` if it is
  public, or once you are invited again; a room nobody is left in may
  not be joinable at all."
- [ ] The pull request says that a real leave was not exercised on
  Beeper's server: the adapter tests against the mock homeserver cover
  the leave, and the account check only answers `n` (the supervisor's
  decision of 2026-12-06 19:50).

## Task K3: The never-joined note on a direct message

The supervisor's K1 found why the owner's `:join @<bridge bot>` opened
an old direct message: step 1 keeps a room in `m.direct` whose target is
only invited. Decided as (c2), widened by the supervisor on 2026-12-06
at 19:50: keep reusing such a room, prefer one where the person joined,
and say so whenever such a room opens, by any path, the room list
included; no threshold and no extra request.

**Slot a. Crates:** `mxt-core`, `mxt-matrix`, and `mxt-tui`'s tests
(their `RoomSummary`s). Second in slot a, after K2.
**Files:** `crates/mxt-matrix/Cargo.toml`, `Cargo.lock`,
`crates/mxt-matrix/src/rooms.rs`, `join.rs`, `adapter/tests/join.rs`;
`crates/mxt-core/src/room.rs`, `rooms.rs` (its tests' summaries),
`app/rooms.rs`, `app/join.rs` (a doc comment), `app/tests.rs`,
`app/tests/join.rs`, `app/tests/links.rs`, `app/tests/jumps.rs`,
`app/tests/room_actions.rs`; `crates/mxt-tui/src/composer.rs` and
`view.rs` (their tests' summaries); `docs/keys.md`, `CHANGELOG.md`.
**Breaking:** no. One status line is new, and among step 1's rooms
`:join @user` prefers one where the person joined, which is a room it
found before; no configuration key, name or stored data changes, and
`RoomSummary` is internal. `### Added` and `### Changed`.

Why the note rides on the summary and not on `Msg::Joined` (design,
"Direct messages the other person never joined"): it must show
whichever way the room opens, and only the room list task sees every
room; the core already keeps each listed room's summary, so `open_at`
reads it without a request, a message or a wait. `Msg::Joined` then
needs no `invitee` at all, so no state appears that the types would
allow without meaning (an `invitee` meaningful only with `Already`),
and neither an `Already(Option<…>)` variant nor the `JoinedHow` churn
it would bring is needed.

- [ ] `crates/mxt-matrix/Cargo.toml`: `jiff.workspace = true`, with a
  comment: the local date of the invite in a room summary's never-joined
  note, in the zone `mxt-tui` dates the timeline in. Commit the
  `Cargo.lock` that the first build writes (only `"jiff"` in
  `mxt-matrix`'s dependencies).
- [ ] Core `room.rs`: `pub struct Invitee { pub user: UserId, pub
  invited: Option<String> }` (`Clone, Debug, PartialEq, Eq`), documented
  (design, "Direct messages the other person never joined"): the other
  person of a direct message, the room's one `m.direct` target, whom the
  store has as invited and who has not joined, and the local date of the
  invite (`%Y-%m-%d`), `None` without its time. `RoomSummary::invitee:
  Option<Invitee>`, documented: `None` for every other room; opening the
  room says it. Every `RoomSummary { … }` in the core's and the tui's
  tests gets `invitee: None`.
- [ ] Core `app/rooms.rs`:
  - `fn never_joined(invitee: &Invitee) -> String`: `<user> has not
    joined this room (invited <date>)`, or `<user> has not joined this
    room` without `invited`.
  - `open_at`: after the focus, when the room switched or `switch` is
    `RoomSwitch::Recorded`, and the room's summary has an `invitee`, the
    status `never_joined(..)` as info. Its doc comment says so: every
    opening, also of the open room by an action or an answer, but not a
    move of the jump list inside the open room.
  - `upsert_room`: when the summary is the open room's, the stored
    summary has an `invitee` and the new one has none, and the status
    line shows `never_joined` of the stored one, the status is hidden
    (`status_shown = false`, as `open_joined` hides `Joining…`). Its doc
    comment says so.
- [ ] Core `app/join.rs`: `open_joined`'s doc comment says that after
  `Already` the note `open_at` sets stays (it is not `Joining…`,
  `Creating a direct message…` or `Looking up …`, so it is not hidden),
  and that `Joined` and `Created` replace it with their status. No code
  change: `Msg::Joined` and `JoinedHow` stay as they are.
- [ ] `mxt-matrix/src/rooms.rs`:
  - `RoomFacts::invitee: Option<Invitee>`, which `summary` copies, so a
    change of it sends `RoomUpserted` as any change of the facts does;
    the tests' `facts()` gets `invitee: None`.
  - `dm_partner_name` becomes `direct_target(room) ->
    Result<Option<(OwnedUserId, Option<RoomMember>)>, Error>`: the
    room's one `m.direct` target when it is a user (as
    `Client::get_dm_rooms` requires one), with their member from the
    store (`get_member_no_sync`, read once, no request). `room_facts`
    calls it for every room: the member's display name for
    `dm_partner_name` where that was read before (a direct message
    without a bridged partner), and `invitee` when the member's
    `membership()` is `MembershipState::Invite`, with `invited:
    member.event().origin_server_ts()` through `date_in`.
  - `Rooms` keeps `zone: TimeZone` (`TimeZone::system()` in
    `Rooms::new`, as the tui's timeline keeps its zone), which `refresh`
    passes to `room_facts`.
  - `fn date_in(ts: MilliSecondsSinceUnixEpoch, zone: &TimeZone) ->
    Option<String>`: `jiff::Timestamp::from_millisecond` of the
    timestamp, `Timestamp::to_zoned_datetime(zone.clone())` (jiff
    `timestamp.rs:1323`, as `crates/mxt-tui/src/timeline_view.rs:811`
    calls it), `strtime::format("%Y-%m-%d", …)`; `None` when the time
    does not convert. Its doc comment names the design's reason for
    formatting in the adapter.
- [ ] `join.rs`:
  - `has_left` becomes `fn step_one(member: Option<&RoomMember>) ->
    StepOne` over `enum StepOne { Left, Stays, Invited }`: left or
    banned; joined or no member event; invited. `lookup`'s step 1 reads
    each candidate's member once (`get_member_no_sync`), drops `Left`,
    and takes the room with the greatest `(step_one != Invited,
    latest_event_timestamp())`, so a room where the person joined, or
    whose member event the store lacks, wins over an invited-only one,
    and the latest activity decides within each; `latest` stays for
    step 4. The comment over step 1 says so.
  - No date and no `Invitee` here: the answer stays `Joined { how:
    Already }`.
  - The lookup's `info!` lines stay as they are, with no IDs.
- [ ] Tests, adapter:
  - `adapter/tests/join.rs`:
    `a_room_in_m_direct_whose_person_is_only_invited_is_opened`:
    `!dm:example.org` joined by the user alone, the bot's member event
    `EventFactory::new().member(ME).invited(BOT)` and `m.direct` for the
    bot (as `a_room_in_m_direct_that_the_user_left_is_skipped` builds
    it); `adapter.creates_nothing()`. `Join(BOT)`, `FindRoom` of
    `matrix:u/bot:example.org` and `CreateDm(BOT)` each answer `Joined {
    how: Already }` with `!dm`.
    `a_room_where_the_person_joined_wins_over_a_newer_invited_only_one`:
    `!old:example.org` with Bob joined and an older message, and
    `!new:example.org` with Bob only invited and a newer message, both in
    `m.direct` for Bob: `Join(BOB)` answers `!old`.
  - `rooms.rs`, the room list task against `MatrixMockServer` (run as
    `a_change_of_the_push_rules_sends_the_changed_rooms_mode_alone` runs
    it): `!dm:example.org` with `m.direct` for the bot and the bot's
    invite at a known `server_ts`: its `RoomUpserted` has `invitee:
    Some(Invitee { user: BOT, invited: date_in(ts, &TimeZone::system())
    })`; then a sync of the bot's join (`EventFactory::new().member(BOT)`)
    and `responses.send` of `!dm`: the next `RoomUpserted` of `!dm` has
    `invitee: None`. A direct message whose target joined, and one
    without the target's member event (the lazy-loading limit), have
    `invitee: None`.
  - `date_in`: a time at 2026-03-01 22:00 UTC gives `2026-03-01` in UTC
    and `2026-03-02` in a fixed +09:00 zone (`TimeZone::fixed`).
- [ ] Tests, core, with a summary whose `invitee` is `Some(Invitee {
  user: "@bot:example.org", invited: Some("2026-03-01") })`:
  - `app/tests/join.rs`: `:join @bot:example.org`, then `Joined { how:
    Already }` for that listed room opens it with `@bot:example.org has
    not joined this room (invited 2026-03-01)` (`Joining…` gone); with
    `invited: None`, `@bot:example.org has not joined this room`; the
    same answer while that room is already open shows the note too;
    `Created` for such a room shows `Created a direct message`; a room
    without `invitee` keeps today's behaviour (no status after
    `Already`).
  - `app/tests/links.rs`: a bare matrix.to user URL, `FindRoom`, then
    `Joined { how: Already }` for that room: the same note.
  - `app/tests/room_actions.rs`: `<CR>` on that room in the room list
    opens it with the note, and `<CR>` on it again while it is open
    says it again; then, with the note still shown, `RoomUpserted` of
    the room without `invitee` (the person joined) hides the status
    (`App::status()` is `None`), and opening another room and that room
    again shows no note; a `RoomUpserted` of another room leaves a shown
    note.
  - `app/tests/jumps.rs`: in that room, with a jump recorded inside it
    as the jump list tests record one, `<C-o>` back to it sets no note.
- [ ] Docs: `docs/keys.md`, "Joining rooms and direct messages": step 1
  reads "a room in your direct messages (`m.direct`) that they have not
  left, or one this run of mxt created with them; one they have joined
  comes before one they were only invited to (see below)"; after the
  paragraph on the question: "When a direct message opens, from the room
  list, with `:join` or in any other way, and the other person was
  invited to it and has not joined, the status line says `<user> has
  not joined this room (invited <date>)`. That can be an old room with a
  bridge's bot from before the bridge was set up again. To get a new
  direct message instead, `:leave` the room and run `:join
  @name:server` again, which then asks `Create a direct message with
  <user>? (y/n)` when it finds no other room."
- [ ] CHANGELOG `### Added`: "Opening a direct message whose other
  person was invited and has not joined, from the room list, with
  `:join @name:server`, a link or any other way, says `<user> has not
  joined this room (invited <date>)`, such as an old room with the bot
  of a bridge that was set up again; `:leave` it and `:join
  @name:server` again to create a new one." `### Changed`: "`:join
  @name:server` opens a direct message the person joined before one
  they were only invited to, even when the latter was active more
  recently."

## Task K4a: Link preview types in the core

**Slot b. Crates:** `mxt-core`. First in slot b; depends on nothing.
**Files:** `crates/mxt-core/src/timeline.rs`, `app/timeline.rs`.
**Breaking:** no. Nothing builds the types before K4b. CHANGELOG: none
(K4c).

- [ ] `timeline.rs`: `pub struct LinkPreview { pub url: String, pub
  title: Option<String>, pub description: Option<String>, pub image:
  Option<LinkImage> }` and `pub struct LinkImage { pub url: String, pub
  dimensions: Option<(u32, u32)> }` (`Clone, Debug, PartialEq, Eq`),
  documented as the design's "Domain model" (`url` the matched URL,
  `LinkImage::url` the `mxc://` URI).
- [ ] `LinkPreview::host(&self) -> &str`, borrowed from `url`: after an
  `http://` or `https://` scheme (any case), the text up to the first
  `/`, `\`, `?` or `#` (browsers end such a host at a `\` too), after
  its last `@`, and without a `:port` (a host in
  `[…]` keeps its brackets and loses only a port after them); an empty
  host, or any other URL, gives the whole `url`. Documented with the
  design's example.
- [ ] `pub fn one_line(text: &str) -> Cow<'_, str>`: each control
  character (`char::is_control`) and U+2028 and U+2029 as a space,
  borrowed when there is none. `app/timeline.rs`'s `push_on_one_line`
  goes, and `reaction_lines` uses `one_line` (its output unchanged).
- [ ] `LinkPreview::view_text(&self) -> String` (design, "Link previews
  in the message view"): the title through `one_line`, the description
  with each control character but `\n` and each U+2028 and U+2029 as a
  space, and the URL through `one_line`, one per line, a missing title
  or description left out, no trailing line break.
- [ ] Tests (`timeline.rs`): `host` of
  `https://user@www.example.org:8443/a?b#c` (`www.example.org`),
  `HTTP://Example.org` (`Example.org`), `https://example.org?x`,
  `https://example.org#x`, `https://evil.example\@good.example/`
  (`evil.example`), `https://[2001:db8::1]:8443/` (`[2001:db8::1]`),
  `https:///a` and `mailto:a@example.org` and `example.org` (the whole
  URL); `view_text` with all three parts, without a title, without a
  description, with `\t` and U+2028 in the title (spaces), with `\n` and
  `\r` in the description (`\n` kept, `\r` a space); `one_line` borrowed
  for plain text. The reaction lines' existing tests still pass.

## Task K4b: The adapter's link previews, and previews keyed by `PreviewRef`

**Slot a. Crates:** `mxt-core`, `mxt-matrix`, `mxt-tui`, `mxt`. Third
in slot a, once K4a is merged.
**Files:** `crates/mxt-core/src/timeline.rs`, `effect.rs`, `msg.rs`,
`app.rs`, `app/previews.rs`, `app/tests/previews.rs`, and the core tests
that build a `TimelineItem` (`timeline.rs`, `app/tests/timeline.rs`);
`crates/mxt-matrix/src/link_previews.rs` (new), `lib.rs`, `timeline.rs`,
`media.rs`, `adapter.rs`, `adapter/tests.rs`, `adapter/tests/previews.rs`,
`adapter/tests/link_previews.rs` (new);
`crates/mxt-tui/src/previews.rs`, `previews/tests.rs`,
`timeline_view.rs`, `terminal.rs`, `view.rs` (its `TimelineItem` in
tests); `crates/mxt/src/config.rs`, `config/tests.rs`, `startup.rs`,
`event_loop.rs`.
**Breaking:** no. The new key defaults to `"on"`, and a configuration
without it loads as before; nothing a user sees changes until K4c
draws the previews (the key is accepted silently meanwhile). The preview
messages and effects are internal. CHANGELOG: none (K4c).

- [ ] Core `timeline.rs`: `TimelineItem::link_previews:
  Vec<LinkPreview>`, documented. `pub struct PreviewRef { pub item:
  ItemRef, pub part: PreviewPart }` and `pub enum PreviewPart { Media,
  Link { index: usize, image: String } }` (`Clone, Debug, PartialEq, Eq,
  Hash`), documented (design, "Several previews per item"). Every
  `TimelineItem { … }` gets `link_previews: Vec::new()`.
- [ ] Core `effect.rs` and `msg.rs`: `MatrixEffect::FetchPreview { room,
  preview: PreviewRef }`, `UiEffect::ShowPreview { preview, bytes }`,
  `UiEffect::PreviewFailed(PreviewRef)`, `Msg::PreviewsWanted {
  timeline, previews: Vec<PreviewRef> }`, `Msg::PreviewFetched { room,
  preview, bytes }`, `Msg::PreviewFailed { room, preview }`; their doc
  comments say an item's own image or a link preview's.
- [ ] Core `app/previews.rs`: the queue holds `PreviewRef`s;
  `images_among` becomes `offered_among(entries, previews)`: of remote
  items, `Media` of an image or a sticker, and `Link { index, image }`
  when the item's `link_previews[index]` has an image whose `url` is
  `image`. The doc comments follow. `app.rs`'s arms pass the renamed
  fields.
- [ ] `mxt-matrix/src/link_previews.rs` (design, "Link previews" in
  "Matrix adapter"; the module doc cites MSC4095 and mautrix-discord):
  - `#[derive(Deserialize)] struct Keys` with `#[serde(rename =
    "m.url_previews")] stable: Option<Value>` and `#[serde(rename =
    "com.beeper.linkpreviews")] unstable: Option<Value>`, and `struct
    Edit { #[serde(rename = "m.new_content")] new_content: Option<Keys>
    }`.
  - `fn keys(event: &EventTimelineItem) -> Option<Keys>`:
    `latest_edit_json()` read as `Edit` (`Raw::get_field::<Edit>
    ("content")`), its `new_content`; else `original_json()` read as
    `Keys`; a deserialization error is `None`.
  - `fn entries(keys: &Keys) -> &[Value]`: `stable` when it is an array,
    else `unstable` when it is one, else none.
  - `struct Read { preview: LinkPreview, source: Option<(ImageInfo,
    MediaSource)> }` and `fn read(entry: &Value) -> Option<Read>`: the
    design's rules (matched URL under either name, non-empty; title and
    description non-blank strings; the image from `matrix:image:encrypted`
    then `beeper:image:encryption` parsed as ruma's `EncryptedFile` with
    a valid `mxc://` `url`, else `og:image` parsed as a valid
    `OwnedMxcUri`; `og:image:width` and `og:image:height` both positive
    and within `u32` for `dimensions`; `matrix:image:size` for the
    `ImageInfo`'s size, with the dimensions and no thumbnail); `None`
    for an entry that is no object, has no matched URL, or has neither
    a title, a description nor an image.
  - `pub(crate) fn link_previews(event) -> Vec<LinkPreview>` and
    `pub(crate) fn image(event, index, image: &str) ->
    Option<(ImageInfo, MediaSource)>`: the `Read`s in order; `image`
    takes the one at `index` when its image's `mxc://` URI is `image`.
- [ ] `timeline.rs` (adapter): `event_entry` fills `link_previews` with
  `link_previews::link_previews(event)` for a `MsgLikeKind::Message`
  while the setting is on, else `Vec::new()`. The setting reaches it as
  `Matrix::start`'s new `link_previews: bool`, which `run_effects` keeps
  and gives each `Subscription::start`, and the forwarding task its
  conversions. Doc comments cite the design.
- [ ] `timeline.rs` (adapter, where `preview_media` and `with_event`
  are, `:507` and `:528`): `preview_media(timeline, preview:
  &PreviewRef)`: `Media` as today; `Link { index, image }` from
  `link_previews::image` with the event `with_event` finds for
  `preview.item`, `None` when it gives nothing. `media.rs`:
  `fetch_preview(client, timeline, preview: &PreviewRef)` keeps its
  path, which an `ImageInfo` without a thumbnail sends to the server's
  thumbnail (plain) or the decrypted file (encrypted). `fetch_image` and
  the message view keep `ItemRef` (`preview_media` of `Media`).
- [ ] `adapter.rs`: `FetchPreview { room, preview }`; `fetch_preview`
  answers with `preview` and logs `item = ?preview.item` only.
- [ ] tui: `previews.rs` keys `kept`, `pending`, `working`, `failed`,
  `targets`, `reported`, the placements and `Placed` by `PreviewRef`
  (doc comments: "the preview", no longer "the item");
  `PreviewLayout::target` takes the preview's key. `timeline_view.rs`:
  the image and sticker slots carry `PreviewRef { item, part: Media }`
  (the layout borrows as it borrows the `ItemRef` today, and
  `choose_targets` makes owned keys where it makes owned `ItemRef`s
  today); no link preview is laid out yet. `terminal.rs`'s
  `ShowPreview` and `PreviewFailed` arms pass the key.
- [ ] `mxt`: `config.rs` reads `ui.timeline.link_previews` with `choice`
  over `"on"` and `"off"`, falling back to on (absent, or unknown after
  the warning), into `Config::link_previews: bool`, documented; the
  key joins `Node::Timeline`'s known keys. `startup.rs` passes it to
  `Matrix::start`. `event_loop.rs`'s fallback answers
  `Msg::PreviewFailed { room, preview }`.
- [ ] Tests, adapter, `link_previews.rs` (constructed `serde_json`
  content in an event's `Raw`): mautrix-discord's entry (`matched_url`,
  `og:title`, `og:description`, `og:image`, width, height, size)
  gives its `LinkPreview` and plain source; `beeper:image:encryption`
  gives an encrypted source and its `url` as the image; the stable names
  in `m.url_previews` likewise; `m.url_previews: []` beside a filled
  `com.beeper.linkpreviews` gives none; `m.url_previews: {}` falls back
  to the unstable array; entries skipped: a string, no matched URL, an
  empty one, only a matched URL; `og:title: 5` dropped with the rest
  kept; `og:image: "https://example.org/a.png"` no image; a zero width
  no dimensions; an edit's `m.new_content` with previews replaces the
  original's, and one without previews gives none; `image` with a wrong
  index or another URI gives `None`.
- [ ] Tests, adapter, `adapter/tests/link_previews.rs` against
  `MatrixMockServer` (events added with `add_timeline_event` of JSON, as
  `adapter/tests/previews.rs` builds them): `SubscribeTimeline` of a room
  with a text message carrying previews gives its item `link_previews`;
  a notice too; a sticker none; an `m.replace` with previews in
  `m.new_content` arrives as the item's `Set` with them, and a second
  edit without previews removes them; a redaction leaves none; with
  `link_previews` off, none. `FetchPreview` of `Link { 0, image }`: a
  plain image asks for the 640 by 480 thumbnail; an encrypted one
  downloads and decrypts the file (the encrypted image of
  `adapter/tests/previews.rs`); `matrix:image:size` of 11 MiB answers
  `PreviewFailed` with no media request; another `image` answers
  `PreviewFailed`. `adapter/tests.rs`'s `Core::report` passes the
  renamed messages on.
- [ ] Tests, core (`app/tests/previews.rs`): an item with two link
  previews, the first with an image: `PreviewsWanted` of `Link { 0,
  "mxc://example.org/image" }` sends `FetchPreview` with it; `Link { 1,
  … }`, `Link { 0, "mxc://example.org/other" }` and `Media` of that text
  item are dropped; after a `Set` of the item whose image changed, the
  old `Link` is dropped; the answers become `ShowPreview { preview }` and
  `PreviewFailed(preview)`; the existing tests pass with `Media`.
- [ ] Tests, tui: `previews/tests.rs` and `timeline_view.rs` tests pass
  with `PreviewRef { …, Media }` keys and assert the same rows, targets
  and reports.
- [ ] Tests, `mxt` (`config/tests.rs`): `link_previews` absent and
  `"on"` give `true`, `"off"` gives `false`, `"yes"` gives `true` with
  the warning `ui.timeline.link_previews: unknown value "yes"; expected
  one of "on", "off" (ignored)`; `the_design_example_loads` uses the
  design's new example line; the document with every key gains
  `link_previews = "off"`.

## Task K4c: Link previews on the screen

**Slot b. Crates:** `mxt-core`, `mxt-tui`. Second in slot b, once K4b is
merged.
**Files:** `crates/mxt-tui/src/timeline_view.rs`, `previews.rs`,
`view.rs`, `previews/tests.rs`; `crates/mxt-core/src/effect.rs`,
`app/timeline.rs`, `app/tests.rs` (the views' tests); `docs/keys.md`,
`docs/configuration.md`, `docs/terminal.md`, `README.md`,
`CHANGELOG.md`.
**Breaking:** no. A message that carries previews takes more rows;
`ui.timeline.link_previews = "off"` brings the timeline back as before.
`### Added`.

- [ ] `timeline_view.rs` (design, "Link previews" in "Timeline" and
  "Several previews per item"):
  - `Rows::previews: Vec<Slot>` replaces `preview: Option<Slot>`.
    `item()` adds, after the body and an image's or sticker's slot, for
    each `link_previews` entry in order: its rows (below) and, unless
    its image is absent or failed, an image slot of `PreviewRef { item,
    part: Link { index, image } }` from `reserve` with the image's
    dimensions; then the reactions and the thread row as today.
  - `fn link_preview_rows(preview, width) -> Vec<Line>`, each row
    starting with a dim `▏ ` (const `LINK_PREVIEW`): the title through
    `one_line`, `DIM` and bold, cut with `fit`; the description through
    `one_line`, `DIM`, wrapped with `wrap` at the width less the prefix,
    at most two rows, the second cut to end with `…` when rows remain;
    `host()` through `one_line`, `DIM`, cut with `fit`. A missing title
    or description has no row.
  - `rows()`: an item taller than the pane with its previews drops the
    rows of all its slots (from the last, so offsets stay valid) before
    the `[+N lines]` cut. `target(index)` becomes `targets(index)`, every
    slot of a remote item; `on_pane`, `margin` and `placed` iterate every
    slot.
- [ ] `previews.rs`: `PreviewLayout::target` serves any slot; nothing
  else changes (K4b keyed it).
- [ ] Core: `ViewContent::Text { text, matches, previews: Vec<String>,
  reactions }`, documented (design, "Link previews in the message
  view"); `view_message` fills `previews` with `LinkPreview::view_text`
  of the item's previews only when its content is `MessageContent::Text
  { .. } | Notice(_) | Emote(_)`, matched by name (the `content =>` arm,
  `app/timeline.rs:498`, also takes files, `Unsupported`, `Redacted` and
  `Undecryptable`, which get none), and none for an image or a sticker;
  `view_help` sends none.
- [ ] `view.rs`: `View::new` appends each preview block after an empty
  line, after the text and before the reaction lines; its doc comment
  says so.
- [ ] Tests, tui (`timeline_view.rs`, with `body_rows`-style helpers and
  `TestBackend` where cells matter): a preview's rows (`▏ ` dim, the title
  bold and cut with `…` at 20 columns, a 300-character description in
  two rows ending with `…`, a short one in one row, the host of
  `https://www.example.org/a`); no title and no description: the host
  row alone; with previews on, an image item with two link previews,
  both with images, lays out in order its `[image: …]` line, its own
  slot, the first preview's rows and slot, and the second preview's rows
  and slot, and `targets` gives `Media`, `Link { 0, … }` and `Link { 1,
  … }` in that order; a preview without an image has no slot; a failed
  link image (`fail`) leaves its rows without the slot; an item that
  would be taller than the pane with its slots has none and keeps its
  text. `view.rs`: the view's text is `text`, an empty line, the
  first block, an empty line, the second block, an empty line, the
  reaction lines; without previews the text as today.
- [ ] Tests, core (`app/tests.rs`): `message.view` on a text item with
  two previews sends `ViewContent::Text { previews }` with their
  `view_text`s in order and the search `matches` unchanged, and so do a
  notice and an emote; a file item (`MessageContent::File`) with
  previews sends `previews` empty; on an image with previews,
  `ViewContent::Image` as today; `:help` has no previews.
- [ ] Docs:
  - `docs/keys.md`, "The screen": after the images sentence: "A link
    preview that a message carries (Beeper and mautrix bridges send
    them; mautrix-discord sends Discord's link embeds) follows it, dim
    and after `▏`: its title in bold, up to two rows of its description
    and the link's host, then its image, sized as an image's preview;
    `<CR>` shows previews in full. mxt never fetches the linked page.
    `ui.timeline.link_previews = "off"` hides them (see
    [Configuration](configuration.md#uitimeline))."
  - `docs/configuration.md`: the example's line becomes `timeline = {
    images = "on", image_rows = 16, link_previews = "on" }  # images,
    link_previews: "on" | "off"; image_rows: 1 to 50`; the `[ui.timeline]`
    table gains `link_previews` | `"on"` | `"on"`, `"off"` | "`"on"`
    shows the link previews that a message carries under it, with their
    images when `images` is on; `"off"` shows none." Under the table:
    "mxt shows only previews that the sender's client or bridge put in
    the message. It never fetches a linked page, and never asks your
    homeserver for a preview, which would hand it the links of messages
    that are encrypted end to bridge. mxt up to 0.1.8 does not know
    `link_previews` and ignores it with a warning."
  - `docs/terminal.md`, "Previews in the timeline": link previews'
    images are previews too, sized and fetched the same way.
  - `README.md`, Features: "link previews that bridges send (never
    fetched by mxt or your homeserver)".
- [ ] CHANGELOG `### Added`: "Link previews: the previews a message
  carries, as the sender's client or bridge sends them (mautrix-discord
  sends Discord's link embeds), show under it, dim: the title, up to two
  rows of the description, the link's host and, with `[ui.timeline]
  images` on, the image; `<CR>` shows them in full. mxt never fetches
  the linked pages and never asks your homeserver for a preview, which
  would hand it the links of encrypted messages. `[ui.timeline]
  link_previews = "off"` hides them."

## Account checks

The orchestrator, on the check device. The check configuration sets,
for these checks only, `ui.read_receipts = "private"`: K3 opens an old
bridged direct message and K4 a bridged channel, and a public receipt in
a bridged room reaches mautrix-discord, which marks the channel read on
Discord (owner work J's finding); a private one is not passed on.
Restore it afterwards. Every question is answered `n`, and no room is
left or joined. A check that the log has no errors allows the SDK's own
`Failed to leave the room` line (design, "Leaving a room"), which only a
leave writes; no check here leaves a room.

After K2, in the real test room only, and nothing leaves (the
supervisor's decision of 2026-12-06 19:50):

1. Open the test room, `:leave` from the timeline: the status line asks
   `Leave <room>? (y/n)`, `<room>` the test room's name as the room list
   shows it; `n`: the question goes, and the room stays listed and open.
2. Open another room, focus the room list, put its cursor on the test
   room, `:leave`: the question names the test room, not the open room;
   `n`: nothing changes, and the other room stays open.
3. Never answer `y`. The real leave is covered by K2's adapter tests
   against the mock homeserver; the K2 pull request says that a real
   leave was not exercised on Beeper's server.

After K3, read-only: `:join @<that bridge bot>` opens the old direct
message without a question and the status line says `@<bot> has not
joined this room (invited <date>)`, the date the room was created; if a
question appears, answer `n`. Open another room, then the old direct
message from the room list (`<CR>` on it): the same status. Do not
leave the room (that is the owner's choice). `:join` of a person with a
direct message in which they joined opens it with no such status, and
so does `<CR>` on that room in the room list. The log says `direct
message lookup: step 1 found a room` and no errors.

After K4c, read-only: open a bridged Discord channel with a message
whose link Discord embedded (an article or a YouTube link; `/https://`
finds one), and take screenshots of the pane: the preview's rows under
the message (`▏`, the title bold, at most two rows of description, the
host), its image below with `images` on, and the message marked
`(edited)` by the bridge's edit. `<CR>` on it: the view shows the
preview in full after the text (screenshot). Restart with
`link_previews = "off"`: no preview rows; with `images = "off"`: the
rows without the image. Restore the configuration. The log has no
errors.

## Questions for the owner

K-1, whether step 1 keeps a room whose target is only invited, is
decided: the supervisor chose (c2) on 2026-12-06 and widened the note to
every opening at 19:50 (Task K3). The others are decided as recommended
in the design, and the review of pull request #126 agrees with each
recommendation; the tasks follow the owner's answer if it differs.

- K-2, `:leave` leaves without forgetting: the room stays in the store
  as left and in `m.direct`, another client may still list it among
  direct messages, and `:join` of its room ID keeps the creators'
  servers as `via`. The alternative is `Room::forget` after the leave,
  which also removes it from `m.direct` and the store (and then such a
  `:join` has no `via` but the room ID's server); step 1 does not need
  the `m.direct` cleanup, since `get_dm_rooms` reads joined rooms only,
  and a forget can come later as its own command. Recommendation: leave
  only.
- K-3, a preview's matched URL against the message: MSC4095 says a
  client SHOULD ignore a preview whose matched URL is not in `body`.
  mautrix-discord takes `matched_url` from Discord's embed URL
  (`portal_convert.go:589`), which Discord may give in another form
  than the posted link ([INFERENCE] a canonical URL after redirects,
  such as `www.youtube.com/watch?v=…` for a `youtu.be` link, or without
  a trailing slash or tracking parameters), so the check would drop
  such previews. Without it, a sender can show a preview whose host
  differs from the link `gx` opens, which the host row makes visible, as
  a link text can differ from its target today; `host()` ends a host at
  `\` as browsers do (Task K4a), which a check would rely on too. The
  alternative: show only previews whose matched URL is among the
  message's links (link spans and bare URLs). Recommendation: no check.
- K-4, the message view shows previews as text (title, description,
  URL) without their images: the view of a text message is the editor,
  the timeline already shows the image, and images in the view would
  need a second layout beside the editor. Recommendation: text only.
