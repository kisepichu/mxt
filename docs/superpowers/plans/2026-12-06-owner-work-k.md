# Owner work K Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Three items of owner work K, decided by the supervisor on
2026-12-06 (K1 was the supervisor's own investigation, the background of
K3). K2: `:leave` (action `room.leave`) leaves the room under the room
list's cursor, or the open room, after `Leave <room>? (y/n)`. K3: the
direct message lookup keeps a room in `m.direct` whose other person was
invited and never joined, and the status line says `<user> has not
joined this room (invited <date>)` when `:join @user` opens one, with
`:leave` then `:join @user` as the way to a new direct message (the
supervisor's recommendation (c2); question K-1 keeps (c1) open). K4:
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
at `y`; failure is `EffectFailed`. K3 (slot a) gives `Msg::Joined` an
`invitee: Option<Invitee>`, set by the adapter's step 1 when the store
has the target as invited, with the invite's local date formatted with
jiff, which `mxt-matrix` then depends on; the core turns it into the
status. K4 is three tasks. K4a (slot b) adds the core's `LinkPreview`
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
1.0.1 (`TimeZone::system`, `fmt::strtime`), serde_json; matrix-sdk's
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
  "Crates and the dependency rule" (jiff for `mxt-matrix`), "Joining
  rooms and direct messages" (`Msg::Joined`, step 1, "Direct messages
  the other person never joined"), "Testing", "Risks" ("Finding an
  existing direct message"); K4a "Domain model" (`TimelineItem`),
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
  in Keep a Changelog's section order, under `## [Unreleased]`: the one
  above `## [0.1.8]` once 0.1.8 is cut from `main` (it is being released
  from `8e095f5`). Each updates the user documentation (`docs/keys.md`,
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
  <reason>`), and a failed preview fetch logs its item at `debug`.
- Breaking changes (`docs/releasing.md`): none of the five tasks is
  breaking, each for the reason in its task. None renames or removes a
  configuration key, keymap table, action or command, none makes a
  configuration stop loading or gives a name another meaning, and none
  moves stored data. K2 adds an action and a command, K3 a status line,
  K4 a key (default `"on"`) and what it shows: `### Added` lines. The
  next release stays a patch release (0.1.9).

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
| K3: the never-joined note | a | `mxt-core`, `mxt-matrix` | K4a |
| K4b: previews read, `PreviewRef` | a | `mxt-core`, `mxt-matrix`, `mxt-tui`, `mxt` | nothing |
| K4a: link preview types | b | `mxt-core` | K2, K3 |
| K4c: link previews drawn | b | `mxt-core`, `mxt-tui` | nothing |

- Slot a starts with K2 (K3's documentation points to `:leave`), then
  K3, then K4b once K4a is merged. Slot b starts with K4a, which depends
  on nothing, and takes K4c once K4b is merged.
- Why the slots: K2 adds a `MatrixEffect` variant, which the adapter's
  `run_effects` matches exhaustively, so it needs slot a; K3 changes
  `join.rs` and `Msg::Joined`, which `mxt-matrix` builds. K4b changes
  `TimelineItem`, the preview messages and effects and the configuration,
  which `mxt-matrix`, `mxt-tui` and `mxt` construct or match. K4a adds
  new core types alone, and K4c changes `ViewContent` and the tui's
  drawing, which only the core and the tui adapter touch.
- Mechanical overlaps, which the second to merge resolves by merging
  `main` and keeping both: `app.rs` (K2, K3, K4b, K4c), `effect.rs` (K2,
  K4b, K4c), `msg.rs` (K3, K4b), core `timeline.rs` (K4a, K4b),
  `app/timeline.rs` (K4a, K4c), `adapter.rs` and `adapter/tests.rs` (K2,
  K4b), `adapter/tests/join.rs` (K3), tui `timeline_view.rs`,
  `previews.rs` and `view.rs` (K4b, K4c), `docs/keys.md` (K2, K3, K4c),
  `docs/configuration.md` (K2, K4c) and `CHANGELOG.md` (K2, K3, K4c).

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
  - `leave(&mut self, room, name, effects)`: the status `Leaving
    <name>…`, `self.leaving = Some(room.clone())`, and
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
    gets an update for the room, and nothing reaches the core (the
    `Core` harness's `try_recv` is empty after the request).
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
    `:join` and its alias or room ID, unless nobody is left in it." The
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
  leave, and a room nobody is left in cannot be joined again."

## Task K3: The direct message lookup notes a person who never joined

The supervisor's K1 found why the owner's `:join @<bridge bot>` opened
an old direct message: step 1 keeps a room in `m.direct` whose target is
only invited. Decided as (c2), pending question K-1.

**Slot a. Crates:** `mxt-core`, `mxt-matrix`. Second in slot a, after
K2.
**Files:** `crates/mxt-matrix/Cargo.toml`, `Cargo.lock`,
`crates/mxt-matrix/src/join.rs`, `adapter/tests/join.rs`;
`crates/mxt-core/src/msg.rs`, `app.rs`, `app/join.rs`,
`app/tests/join.rs`, `app/tests/links.rs` and the other core tests that
build `Msg::Joined`; `docs/keys.md`, `CHANGELOG.md`.
**Breaking:** no. `:join` opens the rooms it opened before; one status
line is new, and `Msg::Joined` is internal. `### Added`.

- [ ] `crates/mxt-matrix/Cargo.toml`: `jiff.workspace = true`, with a
  comment: the local date of an invite in `:join`'s status, in the zone
  `mxt-tui` dates the timeline in. Commit the `Cargo.lock` that the first
  build writes (only `"jiff"` in `mxt-matrix`'s dependencies).
- [ ] `msg.rs`: `pub struct Invitee { pub user: UserId, pub invited:
  Option<String> }`, documented (design, "Direct messages the other
  person never joined"): the other person of the direct message found,
  whom the store has as invited there, and the local date of the invite
  (`%Y-%m-%d`), `None` without its time. `Msg::Joined` gains `invitee:
  Option<Invitee>`, documented: only with `Already`. Every `Msg::Joined`
  in the core and the adapter gets `invitee: None` where it has none.
- [ ] `join.rs`:
  - `has_left` becomes `fn step_one(member: Option<RoomMember>) ->
    StepOne` over `enum StepOne { Left, Stays, Invited(Option<String>)
    }`: left or banned, no member event or joined, or invited with the
    local date of `member.event().origin_server_ts()`. `lookup`'s step 1
    reads each candidate's member once (`get_member_no_sync`), drops
    `Left`, and keeps the latest room with what `step_one` said; `Found`
    gains `invitee: Option<Invitee>`, set from `Invited` with the
    target's user ID, `None` for steps 2 to 4.
  - `direct_message` answers `Already` with the found room's `invitee`,
    for `Join`, `Find` and `Create` alike.
  - `fn local_date(ts: MilliSecondsSinceUnixEpoch) -> Option<String>`:
    `date_in(ts, &TimeZone::system())`; `fn date_in(ts, zone:
    &TimeZone) -> Option<String>`: `jiff::Timestamp::from_millisecond`,
    `to_zoned(zone.clone())`, `strtime::format("%Y-%m-%d", …)`, `None`
    when the time does not convert. Doc comments name the design's
    reason for formatting here.
  - The lookup's `info!` lines stay as they are, with no IDs.
- [ ] Core: `app.rs` passes `invitee` from `Msg::Joined` to `joined`;
  `app/join.rs`: `JoinWait::Room` gains `invitee: Option<Invitee>`;
  `open_joined` with `Already` and an invitee sets the status `<user>
  has not joined this room (invited <date>)`, or `<user> has not joined
  this room` without a date, as info, instead of clearing the waiting
  status; its doc comment says so.
- [ ] Tests, adapter (`adapter/tests/join.rs`):
  - `a_room_in_m_direct_whose_person_is_only_invited_is_opened_with_a_note`:
    `!dm:example.org` joined by the user alone, the bot's member event
    `EventFactory::new().member(ME).invited(BOT).server_ts(ts)`, and
    `m.direct` for the bot (as `a_room_in_m_direct_that_the_user_left_is_skipped`
    builds it); `adapter.creates_nothing()`. `Join(BOT)`, `FindRoom` of
    `matrix:u/bot:example.org` and `CreateDm(BOT)` each answer `Joined
    { how: Already, invitee: Some(Invitee { user: BOT, invited:
    local_date(ts) }) }`.
  - `a_room_in_m_direct_is_opened` expects `invitee: None` (Bob joined).
  - `date_in`: a time at 2026-03-01 22:00 UTC gives `2026-03-01` in UTC
    and `2026-03-02` in a fixed +09:00 zone (`TimeZone::fixed`).
  - Should the decision be (c1) instead, the first test expects
    `NoDirectMessage` for `Join` and `FindRoom` and a `createRoom` for
    `CreateDm`, and is renamed `…_is_passed_over`.
- [ ] Tests, core (`app/tests/join.rs`): `:join @bot:example.org`, then
  `Joined { how: Already, invitee: Some(Invitee { user:
  "@bot:example.org", invited: Some("2026-03-01") }) }` for a listed
  room opens it with `@bot:example.org has not joined this room (invited
  2026-03-01)`; with `invited: None`, `@bot:example.org has not joined
  this room`; through a link (`app/tests/links.rs`, a bare matrix.to
  user URL, `FindRoom` then the same answer) the same status; `invitee:
  None` keeps today's behaviour (no status after `Already`).
- [ ] Docs: `docs/keys.md`, "Joining rooms and direct messages": step 1
  reads "a room in your direct messages (`m.direct`) that they have not
  left (also one they were invited to and never joined, see below), or
  one this run of mxt created with them"; after the paragraph on the
  question: "If the direct message that opens is one they were invited
  to and never joined, the status line says `<user> has not joined this
  room (invited <date>)`. That can be an old room with a bridge's bot
  from before the bridge was set up again. To get a new direct message
  instead, `:leave` the room and run `:join @name:server` again, which
  then asks `Create a direct message with <user>? (y/n)`."
- [ ] CHANGELOG `### Added`: "`:join @name:server`, and `gx` on a link
  to a user, say `<user> has not joined this room (invited <date>)` when
  the direct message they open is one the person was invited to and
  never joined, such as an old room with the bot of a bridge that was
  set up again; `:leave` it and `:join` again to create a new one."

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
  `/`, `?` or `#`, after its last `@`, and without a `:port` (a host in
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
  `https://example.org#x`, `https://[2001:db8::1]:8443/` (`[2001:db8::1]`),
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
- [ ] `media.rs`: `preview_media(timeline, preview: &PreviewRef)`:
  `Media` as today; `Link { index, image }` from `link_previews::image`
  with the event found by `with_event`, `None` when it gives nothing.
  `fetch_preview(client, timeline, preview)` keeps its path, which an
  `ImageInfo` without a thumbnail sends to the server's thumbnail (plain)
  or the decrypted file (encrypted). `fetch_image` and the message
  view keep `ItemRef` (`preview_media` of `Media`).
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
  of the item's previews in the arm for text (the `content =>` arm),
  none for an image or a sticker; `view_help` sends none.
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
  `view_text`s in order and the search `matches` unchanged; on an image
  with previews, `ViewContent::Image` as today; `:help` has no previews.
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
Restore it afterwards. Every question about any room but the test room
is answered `n`, and no room but the test room is left or joined.

After K2, in the test room only:

1. First check, in another client, that the test room has another
   joined member besides the check account (another account of the
   owner's, or a bot). If it has none, do not leave it: a room whose
   last member leaves may not be joinable again; report instead. Note
   the test room's ID.
2. Open the test room, `:leave`: `Leave <room>? (y/n)`; `n`: nothing
   changes. In the room list, put the cursor on the test room while
   another room is open, `:leave`: the question names the test room;
   `n`.
3. With the test room open, `:leave`, `y`: `Leaving <room>…`, then
   `Left <room>`; the room is gone from the list and no room is open.
4. `:join !<test room ID>`: `Joining…`, then `Joined <room>`, and the
   room opens with its history. The log has no errors.

After K3, read-only: `:join @<that bridge bot>` opens the old direct
message without a question and the status line says `@<bot> has not
joined this room (invited <date>)`, the date the room was created; if a
question appears, answer `n`. Do not leave the room (that is the
owner's choice). `:join` of a person with a direct message in which
they joined opens it with no such status. The log says `direct message
lookup: step 1 found a room` and no errors.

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

Each is decided as recommended in the design; the tasks follow the
answer if it differs.

1. K-1, the direct message lookup and a target who is invited but never
   joined (the supervisor's open decision). (c2), written: step 1 keeps
   such a room, `:join` opens it and says `<user> has not joined this
   room (invited <date>)`, and `:leave` then `:join` gives a new direct
   message. (c1): step 1 keeps a room only when the target has joined
   it, or is invited in a room this session created (a room without
   the target's member event would stay, as lazy loading leaves many
   without one). What (c1) changes: K3's adapter drops those rooms in
   `step_one` instead of noting them, `Msg::Joined` gets no `invitee`
   and the core no status; the owner's `:join @<bot>` would then go on
   to steps 2 to 4 and, finding nothing, ask `Create a direct message
   with <bot>? (y/n)`, `y` creating a new room while the old one stays
   in the room list until `:leave`; a person who has not answered an
   invite from an earlier session would get a second room after `y`;
   nothing on the screen would say why. The test flips (above), the
   user documentation's step 1 says "that they have joined", and the
   CHANGELOG line moves to `### Changed`. Recommendation: (c2).
2. K-2, `:leave` leaves without forgetting: the room stays in the
   store as left and in `m.direct`, another client may still list it
   among direct messages, and `:join` of its room ID keeps the creators'
   servers as `via`. The alternative is `Room::forget` after the leave,
   which also removes it from `m.direct` and the store (and then such a
   `:join` has no `via` but the room ID's server). Recommendation: leave
   only.
3. K-3, a preview's matched URL against the message: MSC4095 says a
   client SHOULD ignore a preview whose matched URL is not in `body`.
   mautrix-discord takes `matched_url` from Discord's embed URL
   (`portal_convert.go:589`), which Discord may give in another form
   than the posted link ([INFERENCE] a canonical URL after redirects,
   such as `www.youtube.com/watch?v=…` for a `youtu.be` link), so the
   check would drop such previews. Without it, a sender can show a
   preview whose host differs from the link `gx` opens, which the host
   row makes visible, as a link text can differ from its target today.
   The alternative: show only previews whose matched URL is among the
   message's links (link spans and bare URLs). Recommendation: no check.
4. K-4, the message view shows previews as text (title, description,
   URL) without their images; images in the view would need a second
   layout beside the editor. Recommendation: text only.
