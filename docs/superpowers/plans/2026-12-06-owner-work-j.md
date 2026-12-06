# Owner work J Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Three owner-approved items of owner work J. J1: images and
stickers show their preview in the timeline by default (`[ui.timeline]
images` is `"on"`). J2: `gd` loads older messages until the replied-to
message arrives, in the timeline or thread that holds it, instead of
saying that it is not loaded. J3: `gx` opens links to Matrix rooms,
users and messages (matrix.to links and `matrix:` URIs, and room
mentions when the message has no other link; user mentions never) and
links to Discord messages bridged by mautrix-discord inside mxt, asking
`Join <room>? (y/n)` before it joins a room, as one jump for `<C-o>`;
every other link goes to `files.opener` as now.

**Architecture:** J1 changes one fallback in `mxt`'s configuration and
the documentation. J2 is two tasks. J2a (slot a) replaces
`MatrixEffect::FindThread` and `Msg::ThreadFound` with
`MatrixEffect::LocateEvent` and `Msg::EventLocated { place: EventPlace
}` (`Main`, `Thread(root)`, `Unknown`), or `Msg::LocateFailed` for a
failure other than a 404 or a 403; the adapter reads the event with
`Room::load_or_fetch_event`, from the event cache or with one `/event`
request, and its thread relation. J2b (slot b) makes `gd` load the
timeline that holds the message through the jump list's wait, which
gains an end of its own, `AfterGone::NotLoaded(sought)`. J3 is three
tasks. J3b (slot b) adds the pure parsers, `mxt_core::link` (matrix.to
and `matrix:`) and `mxt_core::link::discord` (Discord message links, the
snowflake's time, the match against a room's bridge-state IDs), and
`room::BridgedChannel`. J3a (slot a) carries each room's bridge-state IDs
in `RoomSummary::bridged`, keeps a pill's `href` on its mention span
(`Inline::Mention { url }`), adds `MatrixEffect::FindRoom` (the room a
link names, without joining) answered by `Msg::Joined { how: Already }`,
the new `Msg::NotJoined { target, invite }` or `Msg::NoDirectMessage`,
and reads `matrix:` URIs in `:join`. J3c (slot b) wires `message.open`
and the link picker: `RichText::links()` offers room mentions only when
the message has no other link, and user mentions never; Matrix links
open their room, ask before a join and go to their event as `gd` does;
Discord links find their room in the room list and their message by
time, through a second wait target, `WaitTarget::Time`; the rest goes to
`files.opener`.

**Tech Stack:** Rust 2024; matrix-sdk and matrix-sdk-ui 0.19.1
(`Room::load_or_fetch_event`, `Client::resolve_room_alias`,
`Room::get_state_events`, `Room::canonical_alias`, `Room::alt_aliases`),
matrix-sdk-common 0.19.1 (`serde_helpers::extract_thread_root`), ruma
0.17.2 / ruma-common 0.20.2 (`MatrixToUri`, `MatrixUri`, `MatrixId`),
ruma-html 0.10.0 (`AnchorUri`);
matrix-sdk's `MatrixMockServer` (`mock_room_event`,
`mock_room_directory_resolve_alias`, `mock_sync`, `mock_room_messages`)
and the `wiremock` mocks of `adapter/tests/join.rs` for tests;
mautrix-discord at `0dd14c1` and mautrix-go at `6bc5698125c2`, read only
(the design cites the lines).

## Global Constraints

- The design is `docs/superpowers/specs/2026-11-18-mxt-design.md`. It
  describes the result of all six tasks and wins over this plan when
  they disagree. Sections per task: J1 "Timeline" (the images line),
  "Files and images" ("Images in the timeline", its bullet "On by
  default"), "Configuration" (the example and "Settings"), "Testing"
  (`mxt`), "Risks" ("Images in the timeline"); J2a and J2b "Domain
  model" (UI state), "Default keymap" (the `gd` row), "Search and jumps"
  (`gd`), "Jump list" (what records, the waits), "Threads" ("Going to the
  replied-to message"), "Action registry", "Testing"; J3b "Files and
  images" ("Links", "Discord message links"), "Testing"; J3a "Domain
  model" (`RoomSummary`, `RichText`), "Matrix adapter" ("Bridge state",
  "HTML bodies"), "Joining
  rooms and direct messages" (the target forms, `MatrixUri::parse`, the
  error text, "Links that `gx` opens"), "Action registry" (`room.join`),
  "Testing", "Risks"; J3c "Modes" (`CONFIRM`), "Timeline" (the cursor),
  "Default keymap" (the `gx` row), "Jump list" (what records, wait
  targets), "Joining rooms and direct messages" (the question), "Files
  and images" (the `gx` bullet, "Links", "Discord message links"),
  "Action registry", "Testing", "Risks".
- Library behaviour is checked in the registry sources
  (`~/.cargo/registry/src/*/`); the design gives file and line for each
  fact a task relies on, mautrix-discord's included.
- Everything in the repository is in English. Tests use made-up
  identifiers (`@alice:example.org`, `!room:example.org`,
  `$event:example.org`, `#mxt:example.org`, Discord IDs such as
  `175928847299117063`), never real ones.
- `mxt-core` keeps the design's dependency rule: `std` and small pure
  crates without I/O, not the SDK, `ruma`, an async runtime, a terminal
  library, `serde` or `toml`. No task adds a dependency: the core decodes
  percent-encoding itself (a few lines), so `Cargo.lock` stays as it is
  and no task runs `nix build`.
- Each task is its own pull request and adds its own `CHANGELOG.md`
  `[Unreleased]` lines, listed in the task (J3b has none: nothing a user
  sees changes until J3c; J2b rewrites J2a's line), in Keep a Changelog's
  section order (`### Added`, `### Changed`, … before the `### Security`
  section already there), keeping the lines of earlier tasks, and updates
  the user documentation (`docs/keys.md`, `docs/configuration.md`,
  `docs/terminal.md`, `README.md`) it changes. No release tag: merging
  is the orchestrator's.
- Slots: worktree b builds only `-p mxt-core` and `-p mxt-tui`; a task
  that touches `mxt-matrix` or `mxt` runs in worktree a, which may build
  the workspace under the heavy-build lock. CI compiles everything for
  every pull request.
- Tests assert specific lines, statuses, effects or cursor positions, not
  whole generated texts that keep growing (the default keymap, `:map`,
  `:help`).
- Breaking changes (`docs/releasing.md`): none of the six tasks is
  breaking, each for the reason in its task. None renames or removes a
  configuration key, keymap table, action or command, none makes a
  configuration stop loading or gives a name another meaning, and none
  moves stored data. J1 changes a default and J2 what `gd` does on a
  message that is not loaded, both behaviour that leaves setups working:
  `### Changed` lines, J1's with the way back. J3a lets `:join` read a
  new form and J3c lets `gx` open links in mxt: `### Added` lines. The
  next release stays a patch release (0.1.7).

## Order and slots

```mermaid
flowchart LR
  J2a["J2a LocateEvent (a)"] --> J2b["J2b gd loads (b)"]
  J3b["J3b link parsing (b)"] --> J3a["J3a link answers (a)"]
  J2a --> J3a
  J3a --> J3c["J3c gx opens links (b)"]
  J2b --> J3c
  J3b --> J3c
  J1["J1 images on (a)"]
```

| Task | Slot | Crates | Runs in parallel with |
|---|---|---|---|
| J2a: locating a message, `LocateEvent` | a | `mxt-core`, `mxt-matrix` | J3b |
| J3a: the adapter's side of links | a | `mxt-core`, `mxt-matrix`, `mxt-tui` (tests) | J2b |
| J1: timeline images on by default | a | `mxt` | J3c |
| J3b: link parsing | b | `mxt-core` | J2a |
| J2b: `gd` loads older messages | b | `mxt-core` | J3a |
| J3c: `gx` opens links in mxt | b | `mxt-core` | J1 |

- Slot a starts with J2a, since J2b waits for it, then J3a (once J3b is
  merged: it uses `room::BridgedChannel`), then J1, which depends on
  nothing and is small. Slot b starts with J3b, which depends on
  nothing, then J2b once J2a is merged, then J3c once J2b and J3a are
  merged.
- Why the slots: J2a changes the adapter's `FindThread` and the core
  types it answers with, which `mxt-matrix` matches exhaustively, so it
  needs slot a. J3a changes `mxt-matrix`'s bridge parsing, HTML
  rendering, room facts and join code, and adds fields to `RoomSummary`
  and `Inline::Mention`, which `mxt-matrix` and `mxt-tui` construct. J1
  changes `mxt`'s configuration, whose tests
  compile `mxt` and so the SDK. J3b, J2b and J3c change the core alone:
  their new types are the core's, and the messages and effects they use
  exist once J2a and J3a are merged.
- Mechanical overlaps, which the second to merge resolves by merging
  `main` and keeping both: `effect.rs` and `msg.rs` (J2a, J3a), `app.rs`
  (J2a, J3a, J2b, J3c), `app/timeline.rs` (J2a, J2b, J3c),
  `app/jumps.rs` (J2a, J2b, J3c), `app/join.rs` (J3a, J3c), `room.rs`
  (J3b, J3a), `rich.rs` and `app/tests/files.rs` (J3a, J3c), `adapter.rs`
  and `adapter/tests.rs` (J2a, J3a), `app/tests/threads.rs` (J2a, J2b),
  `docs/keys.md` (J1, J2a, J2b, J3a, J3c), `docs/configuration.md` (J1,
  J2b, J3a, J3c), `README.md` (J1, J3c) and `CHANGELOG.md` (J1, J2a,
  J2b, J3a, J3c).

## Task J1: Timeline images on by default

The owner uses previews every day and wants them without a setting.

**Slot a. Crates:** `mxt`. Last in slot a; depends on nothing.
**Files:** `crates/mxt/src/config.rs`, `crates/mxt/src/config/tests.rs`;
`docs/configuration.md`, `docs/keys.md`, `docs/terminal.md`,
`README.md`, `CHANGELOG.md`.
**Breaking:** no. The key, its values and their meanings stay; every
configuration loads as before. A configuration with `images = "off"`
keeps previews off, one with `images = "on"` keeps them on, and one
without the key now gets them: a change of a default that leaves setups
working, so a `### Changed` line with the way back.

What a user sees by default (the design's "On by default"): with
`ui.image_preview = "auto"`, a terminal without sixel, kitty or iTerm2
graphics gets half blocks, as WSL without SSH and a tmux whose client
draws neither sixel nor kitty graphics do: each image or sticker as up
to 16 rows of coloured `▀` cells, recognisable rather than readable.
What it costs: the images on and near the pane are fetched (thumbnails
where there are some, at most 10 MiB, kept in the media cache on disk),
decoded on the `mxt-previews` thread, which now starts with every
session, up to 64 previews and 64 MiB in memory, fewer messages on the
pane, and iTerm2 previews resending their rows on each scroll step.
Nothing else read the old default: the core and the matrix adapter
fetch only what the tui adapter asks for after `Tui::enable_previews`,
and `ui.image_preview = "off"` still turns previews off.

- [ ] `config.rs`: `timeline_images` falls back to on (`.unwrap_or(true)`)
  when `images` is absent and, after `choice`'s warning, when it is
  unknown. The doc comment of `Config::timeline_images` says previews are
  on unless `images = "off"`, and a comment at the fallback names the
  design's "Images in the timeline". `startup.rs` stays as it is: it
  calls `Tui::enable_previews` for `Some`, which does nothing with
  `ui.image_preview = "off"`.
- [ ] Tests (`config/tests.rs`): `minimal_file_uses_defaults` expects
  `ImageRows::new(16)`. `timeline_images_are_off_by_default_and_on_with_their_rows`
  becomes `timeline_images_are_on_by_default_with_their_rows`: no
  `[ui.timeline]` gives 16 rows, `image_rows = 12` alone gives 12,
  `images = "off"` gives `None` with and without `image_rows`, `images =
  "on"` gives the rows. The unknown-value test (`images = "yes"`,
  `image_rows = 12`) keeps its warning text (`ui.timeline.images: unknown
  value "yes"; expected one of "off", "on" (ignored)`) and now gives
  `ImageRows::new(12)` (renamed `…_and_previews_stay_on`).
  `the_design_example_loads` uses the design's new example line
  `timeline = { images = "on", image_rows = 16 }`.
- [ ] Docs:
  - `docs/configuration.md`: the example's line becomes `timeline = {
    images = "on", image_rows = 16 }     # images: "on" | "off";
    image_rows: 1 to 50`. The `[ui.timeline]` section's example sets
    `image_rows = 12` alone. The table: `images` defaults to `"on"`,
    which shows image messages and stickers with a preview under their
    line; `"off"` shows the line alone; `ui.image_preview = "off"` turns
    previews off too. Under the table: up to mxt 0.1.6 `images` was
    `"off"` by default, and `images = "off"` keeps that; in a terminal
    without sixel, kitty or iTerm2 graphics, and inside WSL, previews are
    half blocks (link to Terminal setup); previews fetch the images on
    and near the screen, at most 10 MiB each, and keep up to 64 MiB in
    memory. The `image_preview` row's "and with `timeline.images = "on"`
    in the timeline" becomes "and, unless `timeline.images = "off"`, in
    the timeline".
  - `docs/keys.md`, "The screen": an image's or a sticker's preview
    follows its line, at most `ui.timeline.image_rows` rows tall (16 by
    default), unless `ui.timeline.images = "off"`.
  - `docs/terminal.md`: "Images" says previews show in the timeline
    unless `ui.timeline.images = "off"`; "Previews in the timeline"
    starts "Unless `ui.timeline.images = "off"` (previews were off by
    default up to mxt 0.1.6), …", and gains a bullet: a terminal without
    a graphics protocol shows half blocks, and what previews cost (the
    fetches, the memory, the rows), with `images = "off"` as the way to
    turn them off.
  - `README.md`, Features: "images in sixel, kitty, iTerm2 graphics or
    half blocks" becomes "image previews in the timeline and full-size
    images in a view, in sixel, kitty or iTerm2 graphics or half blocks".
- [ ] CHANGELOG `### Changed`: "Image messages and stickers show a
  preview in the timeline by default: `[ui.timeline] images` is `"on"`
  (it was `"off"`). mxt fetches the images on and near the screen (a
  thumbnail when there is one, at most 10 MiB each) and keeps up to
  64 MiB of previews in memory; in a terminal without sixel, kitty or
  iTerm2 graphics, and inside WSL, previews are half blocks.
  `images = "off"` brings back the image's line alone."

## Task J2a: Locating a message, `LocateEvent`

**Slot a. Crates:** `mxt-core`, `mxt-matrix`. First in slot a.
**Files:** `crates/mxt-core/src/effect.rs`, `msg.rs`, `app.rs`,
`app/timeline.rs`, `app/jumps.rs`, `app/tests/threads.rs`,
`app/tests/timeline.rs`; `crates/mxt-matrix/src/adapter.rs`,
`adapter/tests.rs`, `adapter/tests/threads.rs`; `docs/keys.md`,
`CHANGELOG.md`.
**Breaking:** no. An internal effect and message are replaced. What a
user sees: `gd` on a reply to a message in a thread that the event cache
lacks now opens that thread (one request finds it) instead of saying
that the message is not loaded, and a request that fails says so: a
`### Changed` line, which J2b rewrites.

- [ ] `msg.rs`: `pub enum EventPlace { Main, Thread(EventId), Unknown }`,
  documented: in no thread; a reply in the thread with that root; the
  homeserver refuses the event (404 or 403), or the main timeline never
  shows it (a state event, a reaction, a redaction, an edit).
  `Msg::EventLocated { room, event, place }` replaces `ThreadFound`,
  documented as the answer to `LocateEvent`. `Msg::LocateFailed { room,
  event, error }`, documented: `LocateEvent` failed otherwise (no answer
  in time, a 5xx, a rate limit, a store error, an unknown room), `error`
  for the status line.
- [ ] `effect.rs`: `MatrixEffect::LocateEvent { room, event }` replaces
  `FindThread`, documented: where `event` is, from the room's event cache,
  else with one request for the event; answered with `EventLocated` or
  `LocateFailed`, never `EffectFailed`.
- [ ] `adapter.rs`: `locate_event` replaces `find_thread`: the room
  (`sdk_room`), `room.load_or_fetch_event(&event, None)`, then:
  - What it gets: `Unknown` when the main timeline never shows it (a
    small `fn never_shown(raw) -> bool`, the raw event read as JSON as
    `bridges.rs` reads content: a `state_key`, the type `m.reaction` or
    `m.room.redaction`, or `content["m.relates_to"]["rel_type"] ==
    "m.replace"`, which an undecryptable edit keeps in the clear); else
    `extract_thread_root(found.raw())`: a root is `Thread(root)`, none is
    `Main`.
  - An error whose `client_api_error_kind()` is `ErrorKind::NotFound` or
    `ErrorKind::Forbidden` (matrix-sdk `error.rs:428`; ruma-common
    `api/error/kind.rs:124, 192`) is `Unknown`, logged at `debug`
    without IDs. Any other error (an unknown room, an invalid ID, the
    store, the request) answers `LocateFailed` with the adapter `Error`'s
    `brief()` (`without_url`, then `Error::from`), logged as
    `paginate_backwards` logs a failure: `warn!` the brief reason,
    `debug!` the whole.
  - The doc comment gives the design's references (`room/mod.rs:805-818,
    826-858`, the cache left alone at `:845-857`).
- [ ] Core: `app.rs` sends `EventLocated` to `event_located` (renamed from
  `thread_found`) and `LocateFailed` to `locate_failed`. `reply_lookup`
  becomes `event_lookup: Option<EventLookup>`, `struct EventLookup { room:
  RoomId, event: EventId, jump: Option<Jump> }`, `jump` the position when
  `gd` was pressed, dropped where `reply_lookup` was (a key, a paste,
  `reset_timeline`). `jumps.rs`: `App::position` becomes `pub(super)`, and
  `pub(super) fn record_position(&mut self, jump: Jump)` records a
  position taken earlier. `event_located` behaves as `thread_found` did,
  but records the lookup's `jump` instead of the position at the answer
  (with the cursor following the newest message, a message that arrives
  during the request moves it): `Thread(root)` of another thread opens it
  and waits for the message there; `Main`, `Unknown` and the shown
  thread's root say `The replied-to message is not loaded` (J2b replaces
  this). `locate_failed`, when it answers `event_lookup`, takes it and
  shows `Could not look up the replied-to message: <error>` as an error,
  with no jump. `goto_reply` sends `LocateEvent`.
- [ ] Tests, adapter (`adapter/tests/threads.rs`, extending
  `find_thread_answers_from_the_event_cache_without_a_request`):
  - An event the cache has in a thread is `Thread(root)` and one outside
    threads is `Main`, with `mock_room_event()` mounted with `.expect(0)`.
  - An event the cache lacks is read with one request
    (`mock_room_event().room(..).match_event_id().ok(event)` with
    `.expect(1)`), once with an `m.thread` relation (`Thread(root)`) and
    once without (`Main`).
  - A topic (a state event), a reaction, a redaction and an edit
    (`EventFactory`'s `room_topic`, `reaction`, `redaction` and
    `text_msg(..).edit(..)`), each read with one request, are `Unknown`.
  - A 404 `M_NOT_FOUND` and a 403 `M_FORBIDDEN` (`ok_with_template` with
    the status and an `errcode` body) are `Unknown`.
  - A 500 with an `M_UNKNOWN` body (`ok_with_template(ResponseTemplate::
    new(500)…)`, not `error500()`: `mock_room_event()` matches every
    `GET` until `ok` or `ok_with_template` adds the path, matrix-sdk
    `test_utils/mocks/mod.rs:606-610`) is `LocateFailed { error: "the
    homeserver answered 500 M_UNKNOWN" }`; the test client does not
    retry (`RequestConfig::new().disable_retry()`, matrix-sdk
    `test_utils/client.rs:44`).
  - `adapter/tests.rs`: `Core::report` passes `EventLocated` and
    `LocateFailed` on instead of `ThreadFound`, and its doc comment says
    so.
- [ ] Tests, core: the existing `ThreadFound` tests answer with
  `EventLocated` and the three places. `LocateFailed { error: "the request
  failed" }` shows `Could not look up the replied-to message: the request
  failed`, and `<C-o>` then says `No older jump`; one for another event is
  ignored. With the cursor following the newest message, which is the
  reply, a message that arrives between `gd` and `EventLocated { Thread }`
  leaves the jump on the reply: `<C-o>` from the thread goes back to the
  reply, not to the message that arrived.
- [ ] Docs: `docs/keys.md`, Threads, the paragraph after the list: to find
  the thread of a message it does not have, mxt asks your homeserver for
  it once; when that fails, the status line says `Could not look up the
  replied-to message: …`; a message in no thread that the timeline does
  not hold is not loaded, as before (J2b rewrites the paragraph).
- [ ] CHANGELOG `### Changed`: "`gd` on a reply to a message in a thread
  finds that thread even when mxt has not loaded the message, by asking
  your homeserver for the message once; it said that the message was not
  loaded. When asking fails, the status line says `Could not look up the
  replied-to message: …`."

## Task J2b: `gd` loads older messages

**Slot b. Crates:** `mxt-core`. Second in slot b, once J2a is merged.
**Files:** `crates/mxt-core/src/app.rs`, `app/jumps.rs`,
`app/timeline.rs`, `app/thread.rs` (doc comments), `app/tests/threads.rs`,
`app/tests/timeline.rs`, `app/tests/jumps.rs`; `docs/keys.md`,
`docs/configuration.md`, `CHANGELOG.md`.
**Breaking:** no. `message.goto_reply` keeps its name and its `gd`;
configurations load as before. On a message that is not loaded it loads
instead of saying so, and any key stops it: a `### Changed` line, which
replaces J2a's.

Decisions (the design's "Going to the replied-to message"): the lookup
comes first and tells which timeline to load (the main timeline hides
replies in threads, so loading it first would page to the room's start
for a message in a thread); `gd` records its one jump with the answer,
the position taken when it was pressed (J2a's `EventLookup::jump`);
`Unknown` and `LocateFailed` load nothing.

- [ ] `jumps.rs`: `#[derive(Clone, Copy, Debug, PartialEq, Eq)]
  pub(super) enum Sought { Reply }`, documented: what `gd` or a link (J3c
  adds `Link`) looks for, which its status lines name; `fn
  not_loaded(self) -> &'static str` (`The replied-to message is not
  loaded`) and `fn lookup_failed(self) -> &'static str` (`Could not look
  up the replied-to message`). `AfterGone::NotLoaded(Sought)`,
  documented: when the event is gone, the cursor stays where it is and
  the status line shows `not_loaded()` as an error. `arrived` treats it
  as `Follow` (nothing skipped); `jump_grace_over` sets the status
  instead of `follow()`. `Follow` stays for `thread.close` alone; its doc
  comment says so.
- [ ] `app.rs`: `EventLookup` gains `sought: Sought`. Its doc comment and
  the UI state's follow the design.
- [ ] `app/timeline.rs`: `pub(super) fn go_to_event(&mut self, event:
  EventId, sought: Sought, jump: Option<Jump>, effects)`, `jump` the
  position to record, which the caller takes before anything moves
  (`None` when a room switch has recorded the jump): the shown timeline
  holds it: record `jump` and place the cursor; a thread is shown and the
  main timeline aside holds it: record `jump`, leave the thread,
  `place_or_wait(event, AfterGone::NotLoaded(sought))` (not `Follow`: if
  an SDK rebuild drops the message meanwhile, the cursor stays and the
  status line says so, as the design promises); otherwise the status
  `Loading older messages…`, `event_lookup = Some(EventLookup { room,
  event, sought, jump })` and `LocateEvent`. `goto_reply` calls it with
  `Sought::Reply` and `self.position()` (J3c calls it for links).
- [ ] `event_located(room, event, place)`: nothing unless it answers
  `event_lookup`, which it takes. `Unknown`: the status
  `sought.not_loaded()` as an error, no jump. Otherwise record the
  lookup's `jump`, then: `Thread(root)` of another thread: `show_timeline`
  of that thread, then `place_or_wait(event, NotLoaded(sought))`;
  `Thread(root)` of the shown thread: `place_or_wait`; `Main` with the
  main timeline shown: `place_or_wait`; `Main` from a thread:
  `show_timeline` of the main timeline (it closes the thread without
  recording), then `place_or_wait`. `locate_failed(room, event, error)`
  (J2a's, with the lookup's texts): only for `event_lookup`, which it
  takes; the status `<sought.lookup_failed()>: <error>` as an error, no
  jump, nothing loads.
- [ ] Tests (`app/tests/timeline.rs`, `threads.rs`, `jumps.rs`), each
  with a reply whose target is in no loaded timeline:
  - `gd` sends `LocateEvent { room, event }` and shows `Loading older
    messages…`, no jump yet; `EventLocated { Main }` sends
    `PaginateBackwards` of the main timeline; a page without the message
    (`PaginationDone { reached_start: false }`) sends another; the
    message in the next page's diffs puts the cursor on it and clears the
    status; `<C-o>` goes back to the reply and a second `<C-o>` says `No
    older jump` (one jump).
  - The ends: a key between `gd` and the answer, then `EventLocated`:
    no effect, the cursor on the reply; a key while loading: no further
    `PaginateBackwards` after the next page, the cursor stays; a paste
    likewise; `PaginationFailed` shows `Could not load older messages: …`
    and ends the wait; opening another room ends it; `PaginationDone {
    reached_start: true }` without the message starts the grace timer,
    and its `Timeout` shows `The replied-to message is not loaded` with
    the cursor on the reply; the message arriving during the grace
    period gets the cursor.
  - From a thread: `EventLocated { Main }` sends `UnsubscribeThread`,
    loads the main timeline and puts the cursor on the message there,
    and `<C-o>` goes back into the thread to the reply; `Thread` of the
    shown thread sends the thread's `PaginateBackwards`; `Thread` of
    another thread subscribes it and loads it, and when that thread's
    start loads without the message and the grace period passes, the
    status says `The replied-to message is not loaded` (no longer the
    silent follow).
  - `EventLocated { Unknown }`: the status, no effect, and `<C-o>` says
    `No older jump`. `LocateFailed { error: "the request failed" }`: `Could
    not look up the replied-to message: the request failed`, no
    `PaginateBackwards`, and `<C-o>` says `No older jump`.
    `EventLocated` and `LocateFailed` for another event or room are
    ignored.
  - J2a's test of a message that arrives during the lookup, with
    `EventLocated { Main }`: once the message loads, `<C-o>` goes back to
    the reply, not to the message that arrived.
- [ ] Docs: `docs/keys.md`: the `gd` row ("go to the message this one
  replies to, loading older messages until it arrives"); Threads: "In a
  thread", `gd` goes to the replied-to message in the thread or in the
  timeline, loading it; the paragraph after the list (J2a's, rewritten):
  `gd` on a reply whose message is not loaded loads older messages of
  the timeline or thread that holds it, `Loading older messages…`, any
  key stops it, and `The replied-to message is not loaded` when the
  oldest message loads without it or the homeserver does not give it; to
  tell where it is, mxt asks the homeserver for the message once when it
  does not have it yet, and `Could not look up the replied-to message: …`
  when that fails. `docs/configuration.md`, the Actions table:
  `message.goto_reply` says the same in a sentence.
- [ ] CHANGELOG `### Changed`, replacing J2a's line: "`gd` loads older
  messages until the replied-to message arrives, in the timeline or the
  thread that holds it, instead of saying that it is not loaded: the
  status line says `Loading older messages…` meanwhile, any key stops
  it, and `The replied-to message is not loaded` comes only when the
  timeline's (or thread's) oldest message loads without it, or when your
  homeserver does not give it. When mxt does not have the message, it
  asks your homeserver for it once to tell where it is, so a reply to a
  message in a thread finds that thread; when asking fails, the status
  line says `Could not look up the replied-to message: …`."

## Task J3b: Link parsing

**Slot b. Crates:** `mxt-core`. First in slot b.
**Files:** `crates/mxt-core/src/link.rs`, `crates/mxt-core/src/link/discord.rs`
(new), `lib.rs`, `room.rs`.
**Breaking:** no. Nothing calls the parsers before J3c, so nothing a
user sees changes. CHANGELOG: none (J3c).

- [ ] `room.rs`: `pub struct BridgedChannel { pub protocol: String, pub
  network: Option<String>, pub channel: String }`, documented: the
  `protocol.id`, `network.id` and `channel.id` of one bridge state
  event (design, "Bridge state").
- [ ] `link.rs`: `pub enum Link { Matrix(MatrixLink),
  Discord(DiscordMessage), Other }`, `pub enum MatrixLink { Room { room:
  RoomRef, event: Option<EventId> }, User(UserId) }`, `pub enum RoomRef {
  Id(RoomId), Alias(String) }` with `as_str()`, and `Link::parse(url:
  &str) -> Link` (a Matrix link, else a Discord message link, else
  `Other`), with the module documentation pointing to the design's
  "Links":
  - matrix.to: the exact prefix `https://matrix.to/#/`; a trailing `/`
    dropped; the rest split at the first `?` (a second `?` is not read);
    the path, a leading `/` dropped, is one or two segments split on `/`,
    each percent-decoded on its own to non-empty UTF-8; one segment is a
    user (`@`, with a `:`), a room ID (`!` and more) or an alias (`#`,
    with a `:`); two are a room and an event (`$` and more) in either
    order; anything else, an event alone included, is not read. The
    query holds `via=<server>` pairs only, each non-empty; any other key
    is not read.
  - `matrix:`, the scheme in any case: not `matrix://`; a leading `/`
    dropped; a fragment ignored; the path split at `?` and on `/` into
    two or four segments, pairs of a type and an identifier without its
    sigil, percent-decoded: `u` or `user` (`@`), `r` or `room` (`#`),
    `roomid` (`!`), `e` or `event` (`$`); one pair a user or a room,
    two pairs a room and an event in either order (as ruma's
    `parse_with_type` then `parse_with_sigil`); the query holds `via` and
    at most one `action`, nothing else. An unknown type, `e/` alone, and
    a sigil-less identifier that is empty are not read.
  - `fn percent_decode(segment: &str) -> Option<String>`: `%` and two hex
    digits to a byte, anything else as is, `None` for a broken `%`
    sequence or bytes that are not UTF-8.
- [ ] `link/discord.rs`, documented as relying on mautrix-discord (the
  design's "Discord message links", with its references):
  `pub const PROTOCOL: &str = "discordgo";`, `const EPOCH_MS: u64 =
  1_420_070_400_000;`, `pub struct DiscordMessage { pub guild:
  Option<String>, pub channel: String, pub message: u64 }` (`guild` is
  `None` for `@me`), `DiscordMessage::parse(url) -> Option<Self>`
  (`http` or `https`, scheme and host in any case, the hosts
  `discord.com`, `discordapp.com` and their `ptb.` and `canary.`
  subdomains, the path `/channels/<guild or @me>/<channel>/<message>`
  with an optional trailing `/`, then a query or fragment, ignored; each
  ID 1 to 20 ASCII digits that fit in a `u64`), `fn time(&self) ->
  Timestamp` (`(message >> 22) + EPOCH_MS`), `fn is_bridged_by(&self,
  channel: &BridgedChannel) -> bool` (the protocol `discordgo` and the
  same channel, whatever the network: Discord's channel IDs are unique
  snowflakes, and mautrix-discord's bridgev2 rewrite writes `*<guild>` as
  the network), and `fn same_network(&self, channel: &BridgedChannel) ->
  bool` (`channel.network == self.guild`, both `None` for `@me`), which
  only breaks ties between rooms (J3c).
- [ ] Tests (in both modules), each an exact `Link` or `None`:
  - matrix.to: `https://matrix.to/#/!room:example.org`,
    `…/#/%21room%3Aexample.org` and `…/#/!room%3Aexample.org` give
    `Room { Id("!room:example.org"), None }`; `…/#/#mxt:example.org` and
    `…/#/%23mxt%3Aexample.org` an alias; `…/#/@alice:example.org` and
    `…/#/%40alice%3Aexample.org` a user;
    `…/#/!room:example.org/$event:example.org`, the same encoded
    (`%24event%3Aexample.org`), the event first
    (`…/#/$event/!room:example.org`) and with `?via=example.org&via=other.org`
    a room with its event; an alias with an event; an event ID with an
    encoded `/` (`%2F`) stays one event; a trailing `/` is read. Not read
    (`Other`): `?action=join`, `?via=a?via=b`, `…/#/$event:example.org`
    alone, `…/#/+group:example.org`, an empty segment (`…/#/!room//$e`),
    `%ZZ`, `%FF` (not UTF-8), `http://matrix.to/#/…` and
    `https://matrix.to/#/` alone.
  - `matrix:`: `matrix:roomid/room:example.org`, `matrix:r/mxt:example.org`,
    `matrix:room/mxt:example.org`, `matrix:u/alice:example.org`,
    `matrix:user/alice:example.org`,
    `matrix:roomid/room:example.org/e/event:example.org`,
    `matrix:r/mxt:example.org/event/event:example.org`, `MATRIX:r/…`,
    encoded identifiers (`matrix:r/mxt%3Aexample.org`), `?via=example.org`
    and `?action=join` give the expected links. Not read: `matrix:e/event`
    alone, `matrix:x/y`, `matrix:r/`, `matrix://example.org/r/mxt:example.org`,
    `?foo=bar`, two `action`s.
  - Discord: `https://discord.com/channels/81384788765712384/81384788765712384/175928847299117063`
    gives the guild, channel and message, and so do `discordapp.com`,
    `ptb.discord.com`, `canary.discord.com`, `ptb.discordapp.com`,
    `canary.discordapp.com`, `HTTPS://Discord.com/…`, `http://…`, a
    trailing `/`, `?foo` and `#bar`; `…/channels/@me/<channel>/<message>`
    gives no guild. Not read: a channel alone (`…/channels/<g>/<c>`), an
    extra segment, `abc` or `1e5` as an ID, a 21-digit ID or one above
    `u64::MAX`, `discord.gg/…`, `www.discord.com/…`,
    `discord.com.example.org/…`, `x.com/…`.
  - The time: `175928847299117063` gives `1462015105796` (Discord's
    documented 2016-04-30 11:18:25.796 UTC), `0` gives `1420070400000`,
    `1 << 22` gives `1420070400001`.
  - `is_bridged_by`: true for `discordgo` and the channel with the guild
    as network, with `*81384788765712384` (the bridgev2 form) and with
    none, and for an `@me` link with or without a network; false for
    another protocol (`discord`) and another channel. `same_network`:
    true for the guild, false for `*<guild>`, another guild and none; for
    `@me`, true only for none.

## Task J3a: The adapter's side of links

**Slot a. Crates:** `mxt-core`, `mxt-matrix`, `mxt-tui` (tests). Second in
slot a, once J3b is merged.
**Files:** `crates/mxt-core/src/room.rs`, `rooms.rs` (tests), `rich.rs`,
`mention.rs` (tests), `effect.rs`, `msg.rs`, `app.rs`, `app/join.rs`,
`app/tests.rs`, `app/tests/room_actions.rs`, `app/tests/join.rs`,
`app/tests/composer.rs`, `app/tests/files.rs`;
`crates/mxt-tui/src/composer.rs` and `view.rs` (their `RoomSummary`
constructors in tests) and `timeline_view.rs` (its `Inline::Mention`s in
tests); `crates/mxt-matrix/src/bridges.rs`, `rooms.rs`, `html.rs`,
`join.rs`, `error.rs`, `adapter.rs`, `adapter/tests.rs`,
`adapter/tests/join.rs`; `docs/keys.md`, `docs/configuration.md`,
`CHANGELOG.md`.
**Breaking:** no. `:join` reads a new form, `matrix:` URIs, which mxt
0.1.6 took for an invite name and answered `No pending invite matches
…`; every other target reads as before. The error `Joining failed: not a
room alias, room ID, user ID or matrix.to link` now ends `… or Matrix
link`. `FindRoom`, `NotJoined` and a mention's `url` are internal, and
nothing sends `FindRoom` or reads `url` before J3c.

- [ ] `room.rs`: `RoomSummary::bridged: Vec<BridgedChannel>`, documented
  (design, "Domain model"). Every `RoomSummary { … }` gets `bridged:
  Vec::new()`: core `rooms.rs` tests, `app/tests.rs`,
  `app/tests/room_actions.rs`, tui `composer.rs` and `view.rs` tests,
  matrix `rooms.rs`.
- [ ] `rich.rs`: `Inline::Mention { text, target, url: String, spoiler }`,
  `url` documented: the `href` of the anchor the mention comes from, as
  written, `via` included, which `message.open` offers for a room mention
  when the message has no other link and never for a user mention
  (design, "HTML bodies" and "Links"). Every constructor gets it: core
  `rich.rs` tests, `mention.rs`'s
  `mentions_for_edit_keeps_the_user_mentions_still_in_the_body`,
  `app/tests/composer.rs`, `app/tests/files.rs`'s
  `gx_without_a_link_or_an_attachment_has_nothing_to_open` (`url:
  "https://matrix.to/#/@alice:example.org"`, still `Nothing to open`,
  after J3c too, since a user mention is never offered), tui
  `timeline_view.rs` tests. The matches with `..` (`rich.rs`, `html.rs`,
  `timeline_view.rs`) stay.
- [ ] `html.rs`: `Link::Mention { target, url }`, `url` the raw `href`
  that `attribute(element, "href")` already reads (`:177`), which
  `Line::push` copies into `Inline::Mention`; the doc comments of `Link`
  and `mention()` say that a mention keeps its link. Every mention keeps
  its `href`, a user mention's too, which `gx` does not offer (question
  9). The tests' expected mentions gain their `href`s.
- [ ] `bridges.rs`: `Bridge::channels: Vec<BridgedChannel>`;
  `parse_bridge` reads `protocol.id`, `network.id` and `channel.id` as
  strings, blank ones as missing, and gives a channel only with a
  protocol and a channel; `room_bridge` collects the channels of all
  events in its order (`m.bridge` before `uk.half-shot.bridge`), each
  distinct value once. Doc comments cite the design ("Bridge state").
  `rooms.rs`: `RoomFacts::bridged`, empty without a bridge, which
  `summary` copies; the facts compare as now, so a changed channel sends
  `RoomUpserted`.
- [ ] `error.rs`: `NotAJoinTarget` reads "not a room alias, room ID, user
  ID or Matrix link"; its test follows.
- [ ] `join.rs`:
  - `parse` reads `MatrixUri::parse` after `MatrixToUri::parse`, with the
    same mapping from `MatrixId` and the URI's `via()`; its doc comment.
  - `pub(crate) async fn find_room(client, dms, target, to_core)`
    (design, "Links that `gx` opens"): a room target found by
    `joined_room` is `Joined { how: Already }`, or the space error; an
    alias it does not find is resolved with `client.resolve_room_alias`:
    a joined room (not a space) by the answer's `room_id` is `Already`,
    a joined space the space error, any other room `Msg::NotJoined {
    target, invite }`; an `M_NOT_FOUND` answer is `Error::UnknownAlias`.
    A room ID not joined is `NotJoined` without a request. `invite` is
    the room's ID when `client.get_room` has it in `RoomState::Invited`,
    else `None`. Failures of room targets go to the core as `Opening the
    link failed: <reason>` (a `Failure::Link` beside `Failure::Join`).
  - User targets: `direct_message` takes `enum Lookup { Join, Find,
    Create }` instead of `create: bool`; `Find` answers step 4's invite
    with `NotJoined { target, invite: Some(room) }` and does not call
    `room.join()`; `Join` and `Create` stay as they are. `find_room` of a
    user runs under the same lock as `Join` and `CreateDm`.
- [ ] `adapter.rs`: `MatrixEffect::FindRoom { target }` is spawned as
  `Join` is, with `join::find_room`.
- [ ] Core: `effect.rs`: `MatrixEffect::FindRoom { target: String }`,
  documented: the room a link names, or the direct message with the user
  it names, found without joining or creating anything; answered with
  `Joined { how: Already }`, `NotJoined`, `NoDirectMessage` or
  `EffectFailed`. `msg.rs`: `Msg::NotJoined { target: String, invite:
  Option<RoomId> }`, documented. `app.rs` ignores `NotJoined` for now
  (nothing sends `FindRoom` until J3c, which replaces the arm).
  `app/join.rs`: `has_target_form` also takes `matrix:` (the scheme in
  any case) followed by text; its doc comment.
- [ ] Tests:
  - `html.rs`: `<a
    href="https://matrix.to/#/#mxt:example.org?via=other.org">#mxt</a>`
    gives `Inline::Mention { text: "#mxt", target:
    MentionTarget::Room("#mxt:example.org"), url:
    "https://matrix.to/#/#mxt:example.org?via=other.org", spoiler: false
    }`, the `href` as written, `via` included; an anchor to
    `matrix:u/alice:example.org` gives a user mention with that `url`; an
    event permalink stays an `Inline::Link`.
  - `bridges.rs` (constructed JSON in mautrix-discord's shape): a guild
    channel's `m.bridge` and `uk.half-shot.bridge` with the same content
    give one `BridgedChannel { protocol: "discordgo", network:
    Some(guild), channel }`; a direct message's (no `network`) gives
    `network: None`; blank `channel.id` or no `protocol.id` gives none;
    two different channels give two, `m.bridge`'s first.
  - `rooms.rs`: `summary` carries the facts' channels.
  - `adapter/tests/join.rs`, `FindRoom`: a joined room by its ID, its
    canonical alias and an alternative alias is `Already` with no request
    (`mock_room_directory_resolve_alias` and `/join` mounted with
    `.expect(0)`); an alias the store does not know resolved
    (`mock_room_directory_resolve_alias().for_alias(..).ok(room, servers)`,
    `.expect(1)`) to a joined room is `Already`, to another room
    `NotJoined { invite: None }`, with no `/join` request; `.not_found()`
    gives `EffectFailed` "Opening the link failed: no room has this
    alias"; a room ID not joined is `NotJoined { invite: None }` and an
    invited room `NotJoined { invite: Some(id) }`, without a request; a
    joined space is the space error; a user with an `m.direct` room is
    `Already`, with a pending direct invite `NotJoined { invite: Some }`
    and no `/join` request, with none `NoDirectMessage`. `Join` of
    `matrix:r/mxt:example.org?via=other.org` sends `/join` with
    `server_name=other.org`, and `Join` of `matrix:u/alice:example.org`
    finds the direct message as `@alice:example.org` does.
  - `adapter/tests.rs`: `Core::report` passes `NotJoined` on, and its doc
    comment says so; otherwise the `FindRoom` tests time out.
  - Core: `:join matrix:r/mxt:example.org` sends `Join` with the
    argument as typed and `Joining…`; `:join matrix:` alone is read as an
    invite name (`No pending invite matches "matrix:"`).
- [ ] Docs: `docs/keys.md`, the `:join` table: the matrix.to row also
  names `matrix:` URIs (`matrix:r/name:server`, `matrix:roomid/id:server`,
  `matrix:u/name:server`, with `/e/<event>`, `via` and `action`); the
  failure text. `docs/configuration.md`, the Actions table: `room.join`'s
  `target` may be a `matrix:` URI.
- [ ] CHANGELOG `### Added`: "`:join` also takes `matrix:` URIs
  (`matrix:r/mxt:example.org`, `matrix:roomid/…`,
  `matrix:u/alice:example.org`), with their `via` servers, as it takes
  matrix.to links."

## Task J3c: `gx` opens links in mxt

**Slot b. Crates:** `mxt-core`. Last in slot b, once J2b and J3a are
merged.
**Files:** `crates/mxt-core/src/app/links.rs` (new), `rich.rs`, `app.rs`,
`app/join.rs`, `app/jumps.rs`, `app/timeline.rs`, `app/picker.rs`,
`rooms.rs`, `app/tests/links.rs` (new), `app/tests/files.rs`,
`app/tests/jumps.rs`; `docs/keys.md`, `docs/configuration.md`,
`README.md`, `CHANGELOG.md`.
**Breaking:** no. `message.open` keeps its name and `gx`; configurations
load as before. matrix.to links that went to `files.opener` open in mxt,
`matrix:` anchors to messages are offered, room mentions are offered
when the message has no other link (user mentions never), and Discord
message links to bridged channels open the room: added behaviour, an
`### Added` line that says what no longer goes to the opener and what
still does.

- [ ] `rich.rs`: `RichText::links()` returns what `message.open` offers,
  in message order, each once: the URLs of link spans and the bare URLs
  that are offered, and only when there are none, the offered `url`s of
  room mention spans (`MentionTarget::Room`). User mention spans are
  skipped, whatever their `url`, so a message whose only target is a
  user pill offers nothing (design, "Links": mentions as links; question
  9). `fn offered(url: &str) -> bool`: `is_web_url(url)`, or a `matrix:`
  URI that `Link::parse` reads as `Link::Matrix`. The offered filter
  moves here from `open_message`, so that a link that is not offered (a
  `mailto:` anchor) does not hide the mentions. The doc comment of
  `links()` says so.
- [ ] `jumps.rs`: `Sought::Link` (`The linked message is not loaded`,
  `Could not look up the linked message`). `pub(super) enum WaitTarget {
  Event(EventId), Time(Timestamp) }`; `JumpWait { target, then, grace }`;
  `place_or_wait(target: WaitTarget, then, effects)`. `check_jump_wait`
  asks `Timeline::find(&target)`: `At(index)` places the cursor and
  arrives; `Absent` ends the wait as a gone event does, at once (a shared
  `gone(then)` with `jump_grace_over`); `NotYet` paginates or starts the
  grace period as now. At the grace period's end a `Time` target takes
  the first remote item at its time if there is one, else it is gone.
  The jump list's entries, `thread.close` and `go_to_event` pass
  `WaitTarget::Event`.
- [ ] `timeline.rs`: `Timeline::find(&WaitTarget) -> Found { At(usize),
  NotYet, Absent }`: an event: its position or `NotYet`; a time `T`: when
  the first remote item in the entries is older than `T`, the first
  remote item whose timestamp is `T` (`At`) or `Absent`, else `NotYet`;
  local echoes, dividers, the read marker and hidden entries never count.
  `open_message` takes `rich.links()` as they are: one link goes to
  `open_link`, several to the picker; its doc comment. `open_url` stays
  the opener's path (`Opening <url>`).
- [ ] `rooms.rs`: `RoomList::bridged_room(&self, message:
  &DiscordMessage) -> Option<usize>`: the rooms whose `bridged` has a
  channel with `message.is_bridged_by`; among several, first a room with
  such a channel for which `message.same_network` holds, then the latest
  `latest_activity` (`None` last), ties in list order.
- [ ] `app/links.rs` (design, "Links" and "Discord message links"):
  - `open_link(url, effects)`: first `jump = self.position()`, the
    position where `gx` was pressed. `Link::Matrix(Room { Id(id), event
    })` with `id` in the room list: `open_linked(index, event, jump)`;
    any other Matrix link: `find_room(url, name, event, jump)`, `name`
    the alias, room ID or user ID; `Link::Discord(message)`:
    `bridged_room` gives `open_discord(index, message.time())`, none
    gives `open_url(url)`; `Other`: `open_url(url)`.
  - `open_linked(index, event, jump)`: `switching` when that room is not
    the open one; `open_at(index, RoomSwitch::Recorded)`; with an event,
    `go_to_event(event, Sought::Link, if switching { None } else { jump
    })`, since the room switch has recorded the jump.
  - `open_discord(index, time)`: the open room: `record_jump()`, then
    `show_timeline` of its main timeline (closing a thread without
    recording); another room: `open_at(index, Recorded)`; then
    `place_or_wait(WaitTarget::Time(time),
    AfterGone::NotLoaded(Sought::Link))`.
- [ ] `app/join.rs`: `JoinWait::Answer { target, link: Option<LinkOpen>
  }` and `JoinWait::Room { room, how, link: Option<LinkOpen> }`, with
  `struct LinkOpen { name: String, event: Option<EventId>, jump:
  Option<Jump> }`, `jump` the position where `gx` was pressed. `find_room`
  shows `Looking up <name>…`, waits for `target` with the link, and sends
  `FindRoom { target }`. `joined` carries the link into `JoinWait::Room`.
  `open_joined` notes `switching`, opens the room as now (the status
  `Joined <room>`, `Created a direct message`, or clearing `Joining…` or
  a `Looking up …` still shown), then, with an event, `go_to_event(event,
  Sought::Link, if switching { None } else { link.jump })` (an alias
  link to the open room comes back `Already`). `not_joined(target,
  invite)`: when the wait is for `target`, it ends and `Confirm::JoinRoom
  { name, join, event }` is asked, `name` the invite's name from
  `self.invites` when there is one, else the link's name, and `join` the
  invite's room ID or else `target`; otherwise nothing. `join_link(join,
  event)` for `y`: `Joining…`, the wait for `join` with a `LinkOpen` that
  holds the event and no jump (a room not joined is not the open one, so
  `open_at` records the jump), `MatrixEffect::Join { target: join }`.
- [ ] `app.rs`: `Confirm::JoinRoom { name: String, join: String, event:
  Option<EventId> }`, asking `Join <name>? (y/n)`, its `y` running
  `join_link`; `Msg::NotJoined` goes to `not_joined`.
- [ ] `picker.rs`: `PickerKey::Url(url)` goes to `open_link`; the doc
  comment of `accept_picker`.
- [ ] Tests (`app/tests/links.rs` unless named), each with a text message
  whose only link is the one named, built as `html.rs` builds it: a bare
  URL in plain text; an `Inline::Link` for an anchor that stays a link (a
  web link, a link to an event); an `Inline::Mention` with its `url` for
  a pill to a room or a user (`text`, `target` and `url` as `html.rs`
  gives them for that `href`):
  - Fallbacks to the opener, each `OpenUrl(url)` and `Opening <url>`:
    `https://x.com/a`; `https://matrix.to/#/!room:example.org?action=join`
    as a bare URL (ruma rejects the parameter, so an anchor with this
    `href` has no link span); a Discord message link to a channel no
    listed room has; the same link while a room has that channel ID
    under protocol `discord`; a thread's channel (no room has it);
    `https://discord.com/channels/1/2` (a channel alone).
  - What is offered: a `mailto:` anchor alone is not offered (`Nothing to
    open`), and neither is a room pill whose `url` is
    `matrix://example.org/r/mxt:example.org` (ruma reads it, the core
    does not); a user pill alone (`@Alice` to
    `https://matrix.to/#/@alice:example.org`) is not offered either
    (`Nothing to open`, no `FindRoom`); `@alice see https://x.com` (a
    user pill, text, a bare URL) opens `https://x.com` at once
    (`OpenUrl`, no picker, no `FindRoom`); a room pill to
    `matrix:r/mxt:example.org` beside an anchor to
    `matrix:roomid/b:example.org/e/event:example.org` (a link to an
    event) opens the event's room, with no picker; that event anchor
    beside a web link opens the picker with both, in message order; two
    room pills alone (`#mxt` to `https://matrix.to/#/#mxt:example.org`,
    then `#other` to `https://matrix.to/#/#other:example.org`) open the
    picker with their `url`s in message order; a room pill (`#mxt`) and
    a user pill (`@Alice`) open the room alone (`FindRoom`, no picker); a
    room pill beside a `mailto:` anchor is offered alone (`FindRoom`).
  - `app/tests/files.rs`: `gx_without_a_link_or_an_attachment_has_nothing_to_open`
    keeps its user-pill message unchanged, as J3a leaves it: still
    `Nothing to open`, since a user mention is never offered.
  - A room pill to a listed room that is not open
    (`https://matrix.to/#/!b:example.org?via=example.org`) sends
    `SubscribeTimeline` of `!b:example.org`, and no `OpenUrl` or
    `LocateEvent`. With an event (an anchor to
    `https://matrix.to/#/!b:example.org/$e:example.org`), `gx` sends
    `SubscribeTimeline` of `!b:example.org` and, in the same update,
    `LocateEvent { room: "!b:example.org", event: "$e:example.org" }`
    (the new timeline is empty, so the lookup always comes first), with
    `Loading older messages…`. Then the subscription's `Reset` with `$e`
    among its items, and `EventLocated { Main }`: the cursor on `$e`, no
    `PaginateBackwards`, the status cleared. After a `Reset` without
    `$e`, `EventLocated { Main }` sends `PaginateBackwards` of the main
    timeline, and a page whose diffs hold `$e` puts the cursor on it;
    when the start loads without it and the grace period passes, `The
    linked message is not loaded` with the cursor on the newest message;
    `EventLocated { Unknown }` says the same at once, with no
    `PaginateBackwards`; `LocateFailed { error: "the request failed" }`
    says `Could not look up the linked message: the request failed`. A
    link to the open room without an event changes nothing but the focus
    and records no jump; with an event in a thread (`EventLocated {
    Thread }`), that thread opens.
  - The question: an alias pill (`#mxt`, `url`
    `https://matrix.to/#/#mxt:example.org?via=other.org`) sends `FindRoom
    { target: url }` with `Looking up #mxt:example.org…`; `Joined {
    target, room, Already }` opens the room once listed; `NotJoined {
    target, None }` asks `Join #mxt:example.org? (y/n)`; `y` sends `Join
    { target: url }` and `Joining…`, and `Joined { Joined }` and the
    room's `RoomUpserted` open it with `Joined <room>`; `n` (or `<Esc>`)
    sends nothing and leaves `CONFIRM`. The same with an event (an anchor
    to `https://matrix.to/#/#mxt:example.org/$e:example.org`): once the
    room opens, `LocateEvent` follows. `NotJoined { invite:
    Some("!c:example.org") }` with that invite in `Msg::Invites` named
    `Carol` asks `Join Carol? (y/n)` and `y` sends `Join { target:
    "!c:example.org" }`; a room pill to a room ID not listed asks with
    the room ID; a `NotJoined` after a key asks nothing; `:join` of the
    same link sends `Join` at once (no question). A bare matrix.to user
    URL in plain text (`https://matrix.to/#/@alice:example.org`, not a
    pill) sends `FindRoom` with `Looking up @alice:example.org…`;
    `NoDirectMessage` asks `Create a direct message with
    @alice:example.org? (y/n)` and `y` sends `CreateDm`.
  - Discord: a link to the channel of a listed room (`bridged` with
    `discordgo`, the guild and the channel) opens it and paginates; so
    does a room whose channel has the network `*81384788765712384` (the
    form of mautrix-discord's bridgev2 rewrite) or none. The time wait:
    three items at `T` (text, image, image) after an item at `T - 1`:
    the cursor on the text; a first page whose oldest item is at `T` (two
    parts) keeps loading, and the next page with the first part and an
    item at `T - 5` puts the cursor on that first part; items at `T - 5`
    and `T + 5` only: `The linked message is not loaded` at once, no
    further pagination; the start loaded with items newer than `T` only:
    the same after the grace period; the start loaded with items at `T`
    and none older: the cursor on the first after the grace period; a
    local echo at `T` never matches; a key ends the wait. A `@me` link
    finds a room whose channel has no network. Two listed rooms with the
    channel: the one whose network is the link's guild, also when the
    other has later activity; with the guild on both or on neither, the
    one with the latest activity.
  - One jump per open (`app/tests/jumps.rs`): after `gx` to an event in
    another room, `<C-o>` goes back to the link's message and a second
    `<C-o>` says `No older jump`; the same for an event in the open room
    (one entry), for a link from a shown thread to the main timeline, for
    the room opened after `y` and the join, and for a Discord link. With
    the cursor following the newest message, which holds the link to an
    event of the open room, a message that arrives between `gx` and
    `EventLocated` leaves the jump on the link's message.
- [ ] Docs:
  - `docs/keys.md`: the `gx` row ("open the link, Matrix and bridged
    Discord links in mxt (see [Links](#links)), or download and open the
    attachment"). A new `### Links` after the `timeline` paragraphs: what
    `gx` opens in mxt (matrix.to links and `matrix:` URIs to rooms, users
    and messages; room mentions when the message has no other link, so
    `#general see https://x.com` opens the link; never user mentions, so
    `@alice` alone has nothing to open and `@alice see https://x.com`
    opens the link; Discord message links whose channel is bridged here by
    mautrix-discord), the question `Join <room>? (y/n)` before joining
    (only `y` joins; `:join` never asks), a link to a user (a matrix.to
    URL written out, not a pill) as `:join @user` with the question before
    accepting an invite or creating a room, the loading, `The linked
    message is not loaded` and `Could not look up the linked message: …`,
    that each such open is one jump, what goes to `files.opener`
    (everything else, Discord links to channels without a bridged room
    here, to threads and to channels alone), and what is not found
    (messages you sent from Matrix to Discord, which keep their Matrix
    time). The Modes table's `CONFIRM` row adds `gx` before it joins a
    room. The jump list's list adds "`gx` on a link mxt opens itself".
    "Joining rooms and direct messages": `:join` never asks; `gx` on a
    link asks before it joins.
  - `docs/configuration.md`, the Actions table: `message.open` (links to
    Matrix rooms, users and messages and to bridged Discord messages
    open in mxt, and so do room mentions in a message without another
    link, never user mentions; other `http://` and `https://` links with
    `files.opener`; `matrix:` links mxt reads are offered too);
    `jump.back`'s list of jumps adds a link opened in mxt.
  - `README.md`, Features: "`gx` opens Matrix links and links to bridged
    Discord messages inside mxt".
- [ ] CHANGELOG `### Added`: "`gx` opens links to Matrix rooms, users and
  messages (matrix.to links and `matrix:` URIs) inside mxt, so matrix.to
  links no longer go to `files.opener` (the browser). Each open is one
  jump that `<C-o>` goes back from: a room you are in opens, with the
  cursor on the linked message after loading older messages (`The linked
  message is not loaded` when the room's start comes first); for a room
  you are not in, mxt asks `Join <room>? (y/n)`, and only `y` joins; a
  link to a user written out as a URL opens your direct message with
  them, asking before it accepts their invite or creates one. A message
  whose only targets are room mentions (`#general`) opens them the same
  way, and a room mention beside a link leaves `gx` opening the link at
  once; user mentions (`@alice`) never open anything. Links to
  Discord messages (`https://discord.com/channels/<guild>/<channel>/<message>`,
  also `discordapp.com`, `ptb.`, `canary.` and `@me`) open the room that
  mautrix-discord bridges that channel to and find the message by its
  time; links to channels without a bridged room here and to Discord
  threads still go to `files.opener`, and messages you sent from Matrix
  are not found. Every other link goes to `files.opener` as before."

## Account checks

The orchestrator, on the check device, read-only except in the test
room: messages are sent only there, no other room is joined, and every
question `Join …? (y/n)` or `Create a direct message …? (y/n)` about
another room is answered `n`.

After J1: with a configuration without `images`, an image message in
the test room (upload a small test PNG with `:upload` if there is none)
shows a preview under its line; with `images = "off"` the line alone.
Restore the configuration. The log has no errors.

After J2a and J2b, in the test room:

1. Scroll up (`k`, which loads older messages) to a message well above
   the newest ones and reply to it with `r` (`J2 check`).
2. Quit mxt and start it again, open the test room: the reply is near
   the bottom and its target is not loaded. `gd`: `Loading older
   messages…`, then the cursor on the replied-to message. `<C-o>` goes
   back to the reply, `<Tab>` forward.
3. Quit and start again; `gd` on the reply and at once `j`: the wait
   stops, the cursor stays near the reply.
4. If the test room has a thread with a reply to an older reply, `gd`
   there loads the thread's older replies the same way.
5. Delete the `J2 check` reply with `dd`. The log has no errors.

After J3a and J3c. The check configuration sets, for these checks only:

- `ui.read_receipts = "private"`, required. A room that a link opens is
  drawn first with the cursor following its newest message, and a
  receipt goes out as soon as the newest item is on the pane and the
  terminal has focus (the design's "Read receipts"), however quickly the
  room is left. A public receipt in a bridged room reaches
  mautrix-discord, which marks the channel read on Discord
  (`HandleMatrixReadReceipt` → `ChannelMessageAckNoToken`,
  `portal.go:2187-2244` at `0dd14c1`), a write outside the test room; a
  private receipt is not passed to the bridge.
- `files.opener = ["true"]`, which keeps a browser from starting for the
  fallback checks; the status line still says `Opening <url>`.

Restore both settings after the checks. In the test room:

1. A test-room message link: take the event ID of an old test-room
   message (another client's "Copy link to message" on the check
   account, or its event source) and send
   `https://matrix.to/#/<test room ID>/<event ID>?via=<server>`. `gx` on
   it: the cursor goes to the linked message, after `Loading older
   messages…` when it is not loaded; `<C-o>` goes back to the link. Send
   the same as `[m](matrix:roomid/<ID without !>/e/<event ID without $>)`
   (an anchor to an event, which stays a link): `gx` does the same.
   `:join` of the first link opens the test room without a question.
2. A pill to a room the account has not joined (a public alias): send
   `<https://matrix.to/#/#<alias>>` from mxt's composer. The angle
   brackets make it a CommonMark autolink, which the composer's Markdown
   (ruma's `FormattedBody::markdown`, `crates/mxt-matrix/src/timeline.rs:575`)
   sends as an anchor, so it arrives as a room pill whose `href` J3a
   keeps. The composer turns no alias text into a pill
   (`render_mentions` links only the user mentions picked from `@`
   completion), so the alias alone would be plain text, and the URL
   without the brackets a bare URL rather than a pill. `gx` on the
   message says `Looking up #<alias>…`, then asks `Join #<alias>?
   (y/n)`. Answer `n`: nothing is joined, and the room list has no new
   room. Then send `<https://matrix.to/#/#<alias>> https://example.org`:
   `gx` says `Opening https://example.org` at once, with no question.
3. A bridged Discord message: pick a guild channel the check device
   shows that has no unread messages (its room's `m.bridge` state gives
   `channel.id`, and `network.id`, the guild; Discord's "Copy Channel
   Link" gives the same) and one of its messages bridged from Discord
   (not one sent from Matrix), well above its newest messages; read the
   event's `origin_server_ts` (its source in another client) and compute
   the message ID as `(origin_server_ts - 1420070400000) << 22`. Send
   `https://discord.com/channels/<guild>/<channel>/<message ID>` in the
   test room only. `gx`: the bridged room opens with the cursor on that
   message (after loading older messages if needed); `<C-o>` goes back
   to the test room. A channel link,
   `https://discord.com/channels/<guild>/<channel>`, sent in the test
   room, gives `Opening <url>` and opens nothing in mxt.
4. The log has no errors; no room was joined; no message was sent
   outside the test room. Restore `ui.read_receipts` and `files.opener`.

## Questions for the owner

Each is decided as recommended in the design; the tasks follow the
answer if it differs.

1. J3, a link to a user with whom you have a pending direct-message
   invite: `:join @user` accepts the invite without asking; for a link
   the design asks `Join <name>? (y/n)` first, as the supervisor's rule
   (a link joins nothing on one key) covers accepting an invite.
   Recommendation: keep asking for links.
2. J3, alias links: mxt resolves an alias the store does not know before
   asking (one directory request; `y` then resolves it once more), so a
   room you are in under an alias its state does not list opens without
   a question, and an unknown alias fails before the question.
   Recommendation: keep.
3. J2, `gd` sends a request when the event cache lacks the replied-to
   message (`/rooms/{room}/event/{event}`), which `gd` never did; it
   tells which timeline to load instead of paging through the whole room
   for a message in a thread. Recommendation: keep.
4. J2 and J3, a message the homeserver refuses by its ID (404 or 403)
   ends at once with `… is not loaded` instead of loading to the room's
   start, since `/messages` would not give it either; any other failure
   of that request (a timeout, a 5xx) is an error, `Could not look up
   the replied-to message: <reason>` (or `… the linked message …`), and
   loads nothing. Recommendation: keep: 404/403 end at once, other
   failures are an error.
5. J3, Discord links to messages you sent from Matrix through the bridge
   keep the Matrix event's own time and are not found (no nearest
   match, as decided); nor are messages you sent from Discord while the
   bridge double-puppets you the legacy way (a shared-secret login: the
   homeserver ignores the bridge's time for them), nor messages in
   Discord threads (the thread's channel has no room of its own). Finding
   them would need the bridge's database. Recommendation: accept,
   documented.
6. J3, `:join` takes `matrix:` URIs too, since the adapter's parser that
   `gx` needs reads them. Recommendation: keep.
7. J3, bare `matrix:` text in a plain message is not detected as a link;
   only anchors to `matrix:` URIs are (bare detection stays
   `http://`/`https://`). Recommendation: keep.
8. J3, matrix.to links no longer open in the browser, and there is no
   setting to keep them there. Recommendation: none needed.
9. J3, pills as links: most room and user links arrive as mentions
   (pills), anchors to matrix.to links or `matrix:` URIs that mxt shows
   as mentions (Element turns pasted permalinks into them, mautrix-discord
   sends Discord's channel and user mentions as them). `gx` offers them:
   (a) only when the message has no other link: `@alice see
   https://x.com` still opens x.com at once, as today, and `see
   #general` or `@alice` alone opens that room or the direct message,
   with the picker when there are several; (b) always, in message order:
   a mention beside a link then opens the picker, which is common in
   bridged rooms; (c) never: only room and user links written out as
   URLs open in mxt. Recommendation: (a). Decided by the supervisor
   (2026-12-06, 15:05): (a) for room mentions, and user mentions never
   count. A user mention is not a place to go (Element's user pill opens
   the user's info), and bridged Discord replies often carry a mention
   of the person replied to, so `gx` must not start the direct-message
   path from it: `@alice` alone says `Nothing to open`, as today, and
   `:join @user` stays the way to open a direct message. A matrix.to user
   URL written out in the text (not a pill) keeps J3's rule and opens the
   direct message (bare `matrix:` text is not detected, question 7). The
   design and J3a/J3c follow.
