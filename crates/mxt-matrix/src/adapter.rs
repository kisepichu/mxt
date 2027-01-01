//! The `Matrix` handle: runs the tasks that report to the core while the
//! sync loop runs, and executes matrix effects.

use std::{fmt::Display, path::PathBuf, sync::Arc, time::Duration};

use matrix_sdk::{
    Client, Room, RoomMemberships,
    latest_events::LatestEventValue,
    notification_settings::{NotificationSettings, RoomNotificationMode},
    room::{Receipts, RoomMember},
    ruma::{
        OwnedEventId,
        api::{client::receipt::create_receipt, error::ErrorKind},
        events::{AnySyncTimelineEvent, receipt::ReceiptThread},
        serde::Raw,
    },
    serde_helpers::extract_thread_root,
};
use matrix_sdk_ui::Timeline;
use mxt_core::{
    effect::{MatrixEffect, Outgoing},
    ids::{EventId, RoomId, SendId, TimelineId, UserId},
    mention::Member,
    msg::{EventPlace, Msg, SyncState},
    room::NotificationMode,
    settings::ReceiptKind,
    timeline::{ItemRef, PreviewRef},
};
use serde_json::Value;
use tokio::{
    sync::{
        mpsc::{self, UnboundedReceiver, UnboundedSender},
        watch,
    },
    task::{JoinError, JoinSet},
};
use tracing::{debug, warn};

use crate::{
    Error, SyncLoop,
    error::without_url,
    join::{self, DirectMessages},
    media::{self, ThreadUpload},
    recovery, rooms,
    send_queue::{self, Edits},
    timeline::{
        Answer, Subscription, event_id, holds, redact, resend, send_message, toggle_reaction,
    },
};

/// The running matrix adapter.
pub struct Matrix {
    tasks: JoinSet<()>,
    sync: SyncLoop,
}

/// The settings of the configuration that the adapter obeys.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// `ui.read_receipts`: the receipts it sends.
    pub receipts: ReceiptKind,
    /// `ui.timeline.link_previews`: whether timeline items carry the link
    /// previews of their messages (design, "Link previews" in "Matrix
    /// adapter"); off, nothing reads them, so nothing shows or fetches
    /// them.
    pub link_previews: bool,
}

impl Matrix {
    /// Starts the tasks that turn the joined rooms, the sync responses and
    /// room info updates into `Msg::RoomUpserted` / `Msg::RoomRemoved`,
    /// notification settings changes into `Msg::RoomModeChanged`, the sync
    /// loop's state into `Msg::SyncState`, and edits, reactions and
    /// redactions that fail for good, and uploads, into `Msg::EffectFailed`
    /// (see `send_queue`). The effects sent to `effects` run in the
    /// background, as `options` says; failures arrive as
    /// `Msg::EffectFailed`, and sends are answered with `Msg::SendQueued` or
    /// `Msg::SendFailed`, an edit of a sent message only when it leaves the
    /// send queue. Downloads are saved in `download_dir`
    /// (`files.download_dir`), and a leading `~/` in an upload's path stands
    /// for `home`.
    pub async fn start(
        client: Client,
        sync: SyncLoop,
        options: Options,
        download_dir: PathBuf,
        home: PathBuf,
        to_core: UnboundedSender<Msg>,
        effects: UnboundedReceiver<MatrixEffect>,
    ) -> Matrix {
        let settings = client.notification_settings().await;
        let rooms = rooms::Rooms::new(client.clone(), settings.clone(), to_core.clone());
        let files = Files {
            download_dir,
            home,
            preview_timeout: PREVIEW_TIMEOUT,
        };
        let mut tasks = JoinSet::new();
        // First, so the send queue's updates are watched before `watch_sync`
        // enables the queues.
        spawn_send_paths(
            &mut tasks,
            client.clone(),
            settings,
            options,
            files,
            to_core.clone(),
            effects,
        );
        tasks.spawn(watch_sync(client, sync.state(), to_core.clone()));
        tasks.spawn(rooms::run(rooms, sync.rooms()));
        Matrix { tasks, sync }
    }

    /// Waits until one of the tasks or the sync loop panics and returns its
    /// error; pending while they run and once they have all ended otherwise.
    /// The panic hook has restored the terminal by then, so the caller ends
    /// the program. Cancel safe.
    pub async fn panicked(&mut self) -> JoinError {
        tokio::select! {
            error = first_panic(&mut self.tasks) => error,
            error = self.sync.panicked() => error,
        }
    }

    /// Stops the tasks and the sync loop.
    pub async fn stop(mut self) {
        self.tasks.shutdown().await;
        self.sync.stop().await;
    }
}

/// The error of the first task in `tasks` that panics; pending while they
/// run and once they have all ended otherwise. Cancel safe.
pub(crate) async fn first_panic(tasks: &mut JoinSet<()>) -> JoinError {
    while let Some(finished) = tasks.join_next().await {
        if let Err(error) = finished
            && error.is_panic()
        {
            return error;
        }
    }
    std::future::pending().await
}

/// Reports the sync loop's state when it changes; ends with the loop. When
/// the sync connects, the first time and after being offline or retrying,
/// every room's send queue is enabled: the requests that failed with a
/// recoverable error meanwhile go out, in every room, and so do those left
/// from the previous session, also in rooms that are not open.
async fn watch_sync(
    client: Client,
    mut state: watch::Receiver<SyncState>,
    to_core: UnboundedSender<Msg>,
) {
    // The core starts with `Starting`.
    let mut reported = SyncState::Starting;
    loop {
        let current = *state.borrow_and_update();
        if current != reported {
            reported = current;
            let _ = to_core.send(Msg::SyncState(current));
            if current == SyncState::Synced {
                client.send_queue().set_enabled(true).await;
            }
        }
        if state.changed().await.is_err() {
            return;
        }
    }
}

/// Where downloads go, what a leading `~/` in an upload's path stands for,
/// and how long a timeline preview's fetch may take (`PREVIEW_TIMEOUT`).
struct Files {
    download_dir: PathBuf,
    home: PathBuf,
    preview_timeout: Duration,
}

/// Spawns in `tasks` the effects (`run_effects`) and the task that answers
/// and reports the requests leaving the send queue
/// (`send_queue::handle_failures`); the latter's subscription to the send
/// queue's updates is made before any effect runs, so it sees every
/// request's outcome.
fn spawn_send_paths(
    tasks: &mut JoinSet<()>,
    client: Client,
    settings: NotificationSettings,
    options: Options,
    files: Files,
    to_core: UnboundedSender<Msg>,
    effects: UnboundedReceiver<MatrixEffect>,
) {
    let edits = Edits::default();
    tasks.spawn(send_queue::handle_failures(
        client.clone(),
        edits.clone(),
        client.send_queue().subscribe(),
        to_core.clone(),
    ));
    let effects = run_effects(client, settings, options, files, edits, to_core, effects);
    tasks.spawn(effects);
}

/// A request for a room's send queue, see `send_messages`.
enum Queued {
    Message(Arc<Timeline>, SendId, Outgoing),
    /// An upload, into the thread when it names one.
    Upload(Room, PathBuf, Option<ThreadUpload>),
}

/// Subscriptions run in order, so the last one wins; messages and uploads
/// are queued in the order they were sent, by `send_messages`, and
/// notification modes change in order, by `set_modes`; direct message
/// lookups and creations run one at a time (see `DirectMessages`); the rest
/// runs concurrently.
async fn run_effects(
    client: Client,
    settings: NotificationSettings,
    options: Options,
    files: Files,
    edits: Edits,
    to_core: UnboundedSender<Msg>,
    mut queue: UnboundedReceiver<MatrixEffect>,
) {
    let Options {
        receipts,
        link_previews,
    } = options;
    let mut running = JoinSet::new();
    let (sends, to_send) = mpsc::unbounded_channel();
    running.spawn(send_messages(to_send, edits, to_core.clone()));
    let (modes, to_set) = mpsc::unbounded_channel();
    running.spawn(set_modes(client.clone(), settings, to_set, to_core.clone()));
    // The open room's main timeline, and the thread shown in its place; at
    // most one of each.
    let mut main: Option<Subscription> = None;
    let mut thread: Option<Subscription> = None;
    let dms = DirectMessages::default();
    loop {
        tokio::select! {
            effect = queue.recv() => match effect {
                Some(MatrixEffect::SubscribeTimeline(room)) => {
                    if let Some(previous) = main.take() {
                        previous.stop().await;
                    }
                    main = subscribe(&client, TimelineId::main(room), &to_core, link_previews).await;
                }
                Some(MatrixEffect::UnsubscribeTimeline(room)) => {
                    if let Some(open) = main.take_if(|open| *open.room() == room) {
                        open.stop().await;
                    }
                }
                Some(MatrixEffect::SubscribeThread { room, root }) => {
                    if let Some(previous) = thread.take() {
                        previous.stop().await;
                    }
                    let id = TimelineId { room, thread: Some(root) };
                    thread = subscribe(&client, id, &to_core, link_previews).await;
                }
                Some(MatrixEffect::UnsubscribeThread { room, root }) => {
                    let id = TimelineId { room, thread: Some(root) };
                    if let Some(open) = thread.take_if(|open| *open.id() == id) {
                        open.stop().await;
                    }
                }
                Some(MatrixEffect::MarkRoomRead(room)) => {
                    let client = client.clone();
                    let marked = async move { mark_read(&client, &room, receipts).await };
                    running.spawn(reported(&to_core, "Marking the room as read failed", marked));
                }
                Some(MatrixEffect::SendReceipt { room, event }) => {
                    let client = client.clone();
                    let sent = async move { send_receipt(&client, &room, &event, receipts).await };
                    running.spawn(reported(&to_core, "Sending the read receipt failed", sent));
                }
                Some(MatrixEffect::SendThreadReceipt { room, root, event, unthreaded }) => {
                    let client = client.clone();
                    let sent = async move {
                        let thread = (!unthreaded).then_some(&root);
                        send_thread_receipt(&client, &room, thread, &event, receipts).await
                    };
                    running.spawn(reported(&to_core, "Sending the read receipt failed", sent));
                }
                Some(MatrixEffect::PaginateBackwards(id)) => {
                    let open = [main.as_mut(), thread.as_mut()]
                        .into_iter()
                        .flatten()
                        .find(|open| *open.id() == id);
                    match open {
                        Some(open) => open.paginate_backwards(to_core.clone()),
                        // Opening the room or the thread failed, or the
                        // timeline is another; the answer ends the core's
                        // request.
                        None => {
                            let _ = to_core.send(Msg::PaginationFailed {
                                timeline: id,
                                error: Error::TimelineNotOpen.to_string(),
                            });
                        }
                    }
                }
                Some(MatrixEffect::Send { timeline, id, message }) => {
                    match subscribed(&main, &thread, &timeline) {
                        Some(open) => {
                            let _ = sends.send(Queued::Message(open.timeline(), id, message));
                        }
                        None => report_send(&to_core, id, &Error::TimelineNotOpen),
                    }
                }
                Some(MatrixEffect::ToggleReaction { room, item, key }) => {
                    let open = ItemTimelines::of(&main, &thread, &room);
                    let toggled = async move {
                        let timeline = open?.holding(&item).await;
                        toggle_reaction(&timeline, &item, &key).await
                    };
                    running.spawn(reported(&to_core, "Reacting failed", toggled));
                }
                Some(MatrixEffect::Redact { room, item }) => {
                    let open = ItemTimelines::of(&main, &thread, &room);
                    let redacted = async move {
                        let timeline = open?.holding(&item).await;
                        redact(&timeline, &item).await
                    };
                    running.spawn(reported(&to_core, "Deleting the message failed", redacted));
                }
                Some(MatrixEffect::Resend { room, txn }) => {
                    let open = ItemTimelines::of(&main, &thread, &room);
                    let resent = async move {
                        let timeline = open?.holding(&ItemRef::Local(txn.clone())).await;
                        resend(&timeline, &txn).await
                    };
                    running.spawn(reported(&to_core, "Resending the message failed", resent));
                }
                Some(MatrixEffect::LoadMembers(room)) => {
                    running.spawn(load_members(client.clone(), room, to_core.clone()));
                }
                Some(MatrixEffect::SetMode { room, mode }) => {
                    let _ = modes.send((room, mode));
                }
                Some(MatrixEffect::Download { room, item }) => {
                    let (client, dir) = (client.clone(), files.download_dir.clone());
                    let open = ItemTimelines::of(&main, &thread, &room);
                    let downloaded = async move {
                        let timeline = open?.holding(&item).await;
                        media::download(&client, &timeline, &item, dir).await
                    };
                    running.spawn(answered(&to_core, "Downloading the file failed", downloaded));
                }
                Some(MatrixEffect::Upload { timeline, path }) => {
                    match upload_target(&client, &thread, &timeline) {
                        Ok((room, into)) => {
                            let path = media::expand_home(&path, &files.home);
                            let _ = sends.send(Queued::Upload(room, path, into));
                        }
                        Err(error) => report(&to_core, "Uploading the file failed", &error),
                    }
                }
                Some(MatrixEffect::FetchImage { room, item }) => {
                    let client = client.clone();
                    let open = ItemTimelines::of(&main, &thread, &room);
                    let fetched = async move {
                        let timeline = open?.holding(&item).await;
                        media::fetch_image(&client, &timeline, item).await
                    };
                    running.spawn(answered(&to_core, "Loading the image failed", fetched));
                }
                Some(MatrixEffect::FetchReactionImage { url }) => {
                    running.spawn(fetch_reaction_image(client.clone(), url, to_core.clone()));
                }
                Some(MatrixEffect::FetchPreview { room, preview }) => {
                    let open = ItemTimelines::of(&main, &thread, &room);
                    let (limit, to_core) = (files.preview_timeout, to_core.clone());
                    let fetched = fetch_preview(client.clone(), open, room, preview, limit, to_core);
                    running.spawn(fetched);
                }
                Some(MatrixEffect::LocateEvent { room, event }) => {
                    running.spawn(locate_event(client.clone(), room, event, to_core.clone()));
                }
                Some(MatrixEffect::Recover(key)) => {
                    let client = client.clone();
                    // The key is dropped with the task.
                    let recovered = async move {
                        recovery::recover(&client, key.expose()).await?;
                        Ok(Msg::Recovered)
                    };
                    running.spawn(answered(&to_core, "Recovery failed", recovered));
                }
                Some(MatrixEffect::Join { target }) => {
                    running.spawn(join::join(client.clone(), dms.clone(), target, to_core.clone()));
                }
                Some(MatrixEffect::CreateDm { user }) => {
                    let dms = dms.clone();
                    running.spawn(join::create_dm(client.clone(), dms, user, to_core.clone()));
                }
                Some(MatrixEffect::FindRoom { target }) => {
                    let dms = dms.clone();
                    running.spawn(join::find_room(client.clone(), dms, target, to_core.clone()));
                }
                Some(MatrixEffect::Leave { room }) => {
                    let client = client.clone();
                    let left = async move { leave(&client, &room).await };
                    running.spawn(reported(&to_core, "Leaving the room failed", left));
                }
                None => break,
            },
            Some(finished) = running.join_next(), if !running.is_empty() => pass_on(finished),
            Some(finished) = timeline_task(&mut main) => pass_on(finished),
            Some(finished) = timeline_task(&mut thread) => pass_on(finished),
        }
    }
}

/// `effect`, with its failure reported as `what`.
fn reported<F>(
    to_core: &UnboundedSender<Msg>,
    what: &'static str,
    effect: F,
) -> impl Future<Output = ()> + use<F>
where
    F: Future<Output = Result<(), Error>>,
{
    let to_core = to_core.clone();
    async move {
        if let Err(error) = effect.await {
            report(&to_core, what, &error);
        }
    }
}

/// `effect`, with its answer sent to the core, or its failure reported as
/// `what`.
fn answered<F>(
    to_core: &UnboundedSender<Msg>,
    what: &'static str,
    effect: F,
) -> impl Future<Output = ()> + use<F>
where
    F: Future<Output = Result<Msg, Error>>,
{
    let to_core = to_core.clone();
    async move {
        match effect.await {
            Ok(answer) => {
                let _ = to_core.send(answer);
            }
            Err(error) => report(&to_core, what, &error),
        }
    }
}

/// How long a timeline preview's fetch may take: matrix-sdk downloads media
/// without a timeout (matrix-sdk `media.rs:818`), and a download that stalls
/// would hold one of the core's few slots for fetches in flight for good.
const PREVIEW_TIMEOUT: Duration = Duration::from_secs(60);

/// `MatrixEffect::FetchPreview`: answers `Msg::PreviewFetched` with the
/// preview's image from the timeline that holds its item (see
/// `ItemTimelines`), or `Msg::PreviewFailed` for any failure and when the
/// fetch takes longer than `limit`, which only `debug` logs, with the item
/// alone, never a link preview's image: a room can hold many, and the
/// timeline leaves the preview out instead (design, "Logging").
async fn fetch_preview(
    client: Client,
    open: Result<ItemTimelines, Error>,
    room: RoomId,
    preview: PreviewRef,
    limit: Duration,
    to_core: UnboundedSender<Msg>,
) {
    let fetched = async {
        let timeline = open?.holding(&preview.item).await;
        media::fetch_preview(&client, &timeline, &preview).await
    };
    let fetched = tokio::time::timeout(limit, fetched).await;
    let answer = match fetched {
        Ok(Ok(bytes)) => Msg::PreviewFetched {
            room,
            preview,
            bytes,
        },
        Ok(Err(error)) => {
            debug!(item = ?preview.item, "a timeline preview could not be fetched: {error}");
            Msg::PreviewFailed { room, preview }
        }
        Err(_) => {
            debug!(item = ?preview.item, "a timeline preview timed out after {limit:?}");
            Msg::PreviewFailed { room, preview }
        }
    };
    let _ = to_core.send(answer);
}

/// `MatrixEffect::FetchReactionImage`: answers `Msg::ReactionImageFetched`
/// with the image, and nothing when it fails, which only `debug` logs,
/// without the key: an image that does not load leaves its label alone in
/// the message view (design, "Image reactions").
async fn fetch_reaction_image(client: Client, url: String, to_core: UnboundedSender<Msg>) {
    match media::fetch_reaction_image(&client, &url).await {
        Ok(bytes) => {
            let _ = to_core.send(Msg::ReactionImageFetched { url, bytes });
        }
        Err(error) => debug!("an image reaction's image could not be fetched: {error}"),
    }
}

/// Queues the messages and uploads one at a time, in the order they were
/// sent; a message is answered with `Msg::SendQueued` or `Msg::SendFailed`
/// (an edit of a sent message by `send_queue::handle_failures`, once it
/// leaves the send queue), an upload that cannot be queued is reported. A
/// reply or an edit of a sent message fetches its target event first when
/// the event cache lacks it, which can take up to three attempts of the
/// client's request timeout, and an upload reads its file (and fetches the
/// homeserver's upload limit once); a later message must not overtake
/// either, so it waits. Meanwhile the other effects (switching rooms,
/// pagination, receipts) do not wait.
async fn send_messages(
    mut requests: UnboundedReceiver<Queued>,
    edits: Edits,
    to_core: UnboundedSender<Msg>,
) {
    while let Some(request) = requests.recv().await {
        match request {
            Queued::Message(timeline, id, message) => {
                match send_message(&timeline, id, message, &edits).await {
                    Ok(Answer::Now) => {
                        let _ = to_core.send(Msg::SendQueued { id });
                    }
                    Ok(Answer::WhenSent) => {}
                    Err(error) => report_send(&to_core, id, &error),
                }
            }
            Queued::Upload(room, path, thread) => {
                if let Err(error) = media::upload(&room, path, thread).await {
                    report(&to_core, "Uploading the file failed", &error);
                }
            }
        }
    }
}

/// Changes notification modes one at a time, in the order they were asked
/// for: each change reads the push rules the previous one left, so muting
/// and then unmuting a room ends with the room unmuted. The core set the
/// room's mode as it sent the change; a success sends nothing, since the
/// sync's echo of the new rules reaches the core through the room list
/// (see `rooms::run`). A failure leaves the SDK's rules as they were (it
/// applies a change to them only after all its requests succeeded), so
/// the mode it reads goes to the core as `Msg::RoomModeChanged`, which
/// puts the core's mode back, before the error (design, "Notification
/// modes"). The core's room IDs come from the SDK, so they parse.
async fn set_modes(
    client: Client,
    settings: NotificationSettings,
    mut changes: UnboundedReceiver<(RoomId, NotificationMode)>,
    to_core: UnboundedSender<Msg>,
) {
    while let Some((room, mode)) = changes.recv().await {
        let what = match mode {
            NotificationMode::Mute => "Muting the room failed",
            NotificationMode::Default => "Unmuting the room failed",
            NotificationMode::AllMessages | NotificationMode::MentionsAndKeywords => {
                "Changing the room's notifications failed"
            }
        };
        let Ok(id) = ruma::RoomId::parse(room.as_str()) else {
            report(&to_core, what, &Error::UnknownRoom);
            continue;
        };
        let Err(error) = set_mode(&client, &settings, &id, mode).await else {
            continue;
        };
        let sdk_mode = rooms::notification_mode(&settings, &id).await;
        let _ = to_core.send(Msg::RoomModeChanged {
            room,
            mode: sdk_mode,
        });
        report(&to_core, what, &error);
    }
}

/// Sets the room's mode to `mode` (design, "Notification modes"): `Mute`,
/// `AllMessages` and `MentionsAndKeywords` through
/// `set_room_notification_mode`, which puts the room's new rule and then
/// deletes its other rules, and does nothing when the room has the mode
/// already; `Default` removes the room's rules, so the account default
/// applies again. A room the client does not know fails before any
/// request.
async fn set_mode(
    client: &Client,
    settings: &NotificationSettings,
    room: &ruma::RoomId,
    mode: NotificationMode,
) -> Result<(), Error> {
    client.get_room(room).ok_or(Error::UnknownRoom)?;
    let changed = match mode {
        NotificationMode::Default => settings.delete_user_defined_room_rules(room).await,
        NotificationMode::AllMessages => {
            let mode = RoomNotificationMode::AllMessages;
            settings.set_room_notification_mode(room, mode).await
        }
        NotificationMode::MentionsAndKeywords => {
            let mode = RoomNotificationMode::MentionsAndKeywordsOnly;
            settings.set_room_notification_mode(room, mode).await
        }
        NotificationMode::Mute => {
            let mode = RoomNotificationMode::Mute;
            settings.set_room_notification_mode(room, mode).await
        }
    };
    changed.map_err(Error::NotificationSettings)
}

/// `room`'s main timeline if it is the open one.
fn open_timeline(main: &Option<Subscription>, room: &RoomId) -> Result<Arc<Timeline>, Error> {
    main.as_ref()
        .filter(|open| open.room() == room)
        .map(Subscription::timeline)
        .ok_or(Error::TimelineNotOpen)
}

/// The subscription of `id`: the open room's main timeline or its thread.
fn subscribed<'a>(
    main: &'a Option<Subscription>,
    thread: &'a Option<Subscription>,
    id: &TimelineId,
) -> Option<&'a Subscription> {
    [main, thread]
        .into_iter()
        .flatten()
        .find(|open| open.id() == id)
}

/// The timelines an effect on an item of a room acts on (reactions,
/// redactions, resending, downloads, images): the open thread's, which
/// alone holds the replies in the thread, when it holds the item, else the
/// room's main timeline, which holds the root too.
struct ItemTimelines {
    main: Arc<Timeline>,
    thread: Option<Arc<Timeline>>,
}

impl ItemTimelines {
    /// `room`'s timelines while it is the open room.
    fn of(
        main: &Option<Subscription>,
        thread: &Option<Subscription>,
        room: &RoomId,
    ) -> Result<ItemTimelines, Error> {
        let thread = thread.as_ref().filter(|open| open.room() == room);
        Ok(ItemTimelines {
            main: open_timeline(main, room)?,
            thread: thread.map(Subscription::timeline),
        })
    }

    async fn holding(self, item: &ItemRef) -> Arc<Timeline> {
        if let Some(thread) = self.thread
            && holds(&thread, item).await
        {
            return thread;
        }
        self.main
    }
}

/// Where an upload to `timeline` goes: the room, and for a thread its root
/// and timeline, which has to be the open thread's.
fn upload_target(
    client: &Client,
    thread: &Option<Subscription>,
    timeline: &TimelineId,
) -> Result<(Room, Option<ThreadUpload>), Error> {
    let Some(root) = &timeline.thread else {
        return Ok((sdk_room(client, &timeline.room)?, None));
    };
    let open = thread
        .as_ref()
        .filter(|open| open.id() == timeline)
        .ok_or(Error::TimelineNotOpen)?;
    let thread = ThreadUpload {
        root: event_id(root)?,
        timeline: open.timeline(),
    };
    Ok((thread.timeline.room().clone(), Some(thread)))
}

/// Answers with `Msg::MembersLoaded` at least once, so mention completion
/// does not wait for an answer that never comes. With lazy-loaded members,
/// the ones the store has (the senders of loaded events, for example) go
/// first, so completion works while the full list loads, which takes a
/// while in large bridged rooms; then the full list. This is the one full
/// load above `MEMBERS_FETCH_LIMIT` too: completion needs it, and the core
/// asks once per room. When loading fails, what loaded before stays, or the
/// answer is empty.
async fn load_members(client: Client, room: RoomId, to_core: UnboundedSender<Msg>) {
    let answer = |members: Vec<RoomMember>| {
        let members = members.iter().map(member).collect();
        let _ = to_core.send(Msg::MembersLoaded {
            room: room.clone(),
            members,
        });
    };
    let mut answered = false;
    let loaded = async {
        let sdk_room = sdk_room(&client, &room)?;
        let sdk_error = |error| Error::from(without_url(error));
        if !sdk_room.are_members_synced() {
            let stored = sdk_room.members_no_sync(RoomMemberships::JOIN).await;
            answer(stored.map_err(sdk_error)?);
            answered = true;
        }
        let all = sdk_room.members(RoomMemberships::JOIN).await;
        all.map_err(sdk_error)
    }
    .await;
    match loaded {
        Ok(members) => answer(members),
        Err(error) => {
            report(&to_core, "Loading the room's members failed", &error);
            if !answered {
                answer(Vec::new());
            }
        }
    }
}

fn member(member: &RoomMember) -> Member {
    Member {
        user: UserId::new(member.user_id().as_str()),
        display_name: member.display_name().map(ToOwned::to_owned),
    }
}

/// The timeline `id`, the room's main timeline or a thread's, its items
/// with their link previews when `link_previews` is on; classic sync
/// delivers every room's events already.
async fn subscribe(
    client: &Client,
    id: TimelineId,
    to_core: &UnboundedSender<Msg>,
    link_previews: bool,
) -> Option<Subscription> {
    let what = match id.thread {
        None => "Opening the room failed",
        Some(_) => "Opening the thread failed",
    };
    let started = match sdk_room(client, &id.room) {
        Ok(sdk_room) => Subscription::start(&sdk_room, id, to_core.clone(), link_previews).await,
        Err(error) => Err(error),
    };
    started
        .inspect_err(|error| report(to_core, what, error))
        .ok()
}

/// The next task of the subscription that ended; `None` without a
/// subscription or without tasks, which disables the `select!` branch until
/// the next turn.
async fn timeline_task(timeline: &mut Option<Subscription>) -> Option<Result<(), JoinError>> {
    timeline.as_mut()?.join_next().await
}

/// A panic is passed on, so `Matrix::panicked` sees it.
fn pass_on(finished: Result<(), JoinError>) {
    match finished {
        Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
        Err(error) => warn!("a matrix effect task ended abnormally: {error}"),
        Ok(()) => {}
    }
}

/// A receipt of the configured kind and the fully read marker for the room's
/// latest event as the room list knows it, which also clears the manual
/// unread mark. Without a remote latest event, only the mark is cleared.
async fn mark_read(client: &Client, room: &RoomId, receipts: ReceiptKind) -> Result<(), Error> {
    let room = sdk_room(client, room)?;
    let latest = match room.latest_event() {
        LatestEventValue::Remote(event) => event.event_id().map(ToOwned::to_owned),
        _ => None,
    };
    let sent = match latest {
        Some(event) => {
            room.send_multiple_receipts(read_up_to(event, receipts))
                .await
        }
        None => room.set_unread_flag(false).await,
    };
    sent.map_err(|error| without_url(error).into())
}

/// A receipt of the configured kind and the fully read marker for `event`.
async fn send_receipt(
    client: &Client,
    room: &RoomId,
    event: &EventId,
    receipts: ReceiptKind,
) -> Result<(), Error> {
    let room = sdk_room(client, room)?;
    let event = event_id(event)?;
    room.send_multiple_receipts(read_up_to(event, receipts))
        .await
        .map_err(|error| without_url(error).into())
}

/// One receipt of the configured kind on `event`, threaded in `thread`, or
/// unthreaded without one (design, "Threads"). It moves no fully read
/// marker, and an unthreaded one clears the room's manual unread mark.
async fn send_thread_receipt(
    client: &Client,
    room: &RoomId,
    thread: Option<&EventId>,
    event: &EventId,
    receipts: ReceiptKind,
) -> Result<(), Error> {
    let room = sdk_room(client, room)?;
    let thread = match thread {
        Some(root) => ReceiptThread::Thread(event_id(root)?),
        None => ReceiptThread::Unthreaded,
    };
    let kind = match receipts {
        ReceiptKind::Public => create_receipt::v3::ReceiptType::Read,
        ReceiptKind::Private => create_receipt::v3::ReceiptType::ReadPrivate,
    };
    room.send_single_receipt(kind, thread, event_id(event)?)
        .await
        .map_err(|error| without_url(error).into())
}

/// `MatrixEffect::Leave` (design, "Leaving a room"): `Room::leave` sends
/// the leave for the room and for each predecessor the user is in, takes
/// an `M_FORBIDDEN` answer as left, and marks the room left in the store
/// (matrix-sdk 0.19.1 `room/mod.rs:463-514`; matrix-sdk-base
/// `client.rs:569-592`), whose room info update makes the room list task
/// send `Msg::RoomRemoved`. A failure of the room's own request is the
/// error; a predecessor's the SDK only logs.
async fn leave(client: &Client, room: &RoomId) -> Result<(), Error> {
    sdk_room(client, room)?
        .leave()
        .await
        .map_err(|error| Error::from(without_url(error)))
}

/// `MatrixEffect::LocateEvent` (design, "Going to the replied-to message"):
/// answers `Msg::EventLocated` with where `event` is, or `Msg::LocateFailed`
/// with the brief error, logged as a failed page of older messages is.
async fn locate_event(client: Client, room: RoomId, event: EventId, to_core: UnboundedSender<Msg>) {
    let answer = match event_place(&client, &room, &event).await {
        Ok(place) => Msg::EventLocated { room, event, place },
        Err(error) => {
            let brief = error.brief().to_string();
            warn!("Looking up the replied-to message failed: {brief}");
            debug!("Looking up the replied-to message failed: {error}");
            Msg::LocateFailed {
                room,
                event,
                error: brief,
            }
        }
    };
    let _ = to_core.send(answer);
}

/// Where `event` is, read with `Room::load_or_fetch_event` (matrix-sdk
/// `room/mod.rs:826-858`): from the room's event cache, in memory and in
/// its store, and only when the cache lacks it with one
/// `GET /rooms/{roomId}/event/{eventId}` (`Room::event`, `:805-818`), which
/// decrypts it and leaves the cache alone (`:845-857`). An event the main
/// timeline never shows is `Unknown`; otherwise its thread relation, which
/// a decrypted event keeps, tells its thread. A 404 `M_NOT_FOUND` or a 403
/// `M_FORBIDDEN` is `Unknown` too, logged at `debug`; any other failure is
/// the error, since it says nothing about where the event is.
async fn event_place(client: &Client, room: &RoomId, event: &EventId) -> Result<EventPlace, Error> {
    let room = sdk_room(client, room)?;
    let event = event_id(event)?;
    let found = match room.load_or_fetch_event(&event, None).await {
        Ok(found) => found,
        Err(error) => {
            return match error.client_api_error_kind() {
                Some(kind @ (ErrorKind::NotFound | ErrorKind::Forbidden)) => {
                    debug!(
                        "The homeserver refused the replied-to message: {}",
                        kind.errcode()
                    );
                    Ok(EventPlace::Unknown)
                }
                _ => Err(without_url(error).into()),
            };
        }
    };
    if never_shown(found.raw()) {
        return Ok(EventPlace::Unknown);
    }
    Ok(match extract_thread_root(found.raw()) {
        Some(root) => EventPlace::Thread(EventId::new(root.as_str())),
        None => EventPlace::Main,
    })
}

/// Whether the main timeline never shows the event, so loading it would
/// page through the whole room for nothing: a state event (it has a
/// `state_key`), a reaction, a redaction, or an edit, whose relation an
/// encrypted event keeps in the clear. Read as JSON, as `bridges` reads
/// state contents.
fn never_shown(raw: &Raw<AnySyncTimelineEvent>) -> bool {
    let field = |name: &str| raw.get_field::<Value>(name).ok().flatten();
    if field("state_key").is_some() {
        return true;
    }
    if field("type")
        .as_ref()
        .and_then(Value::as_str)
        .is_some_and(|kind| matches!(kind, "m.reaction" | "m.room.redaction"))
    {
        return true;
    }
    field("content").is_some_and(|content| content["m.relates_to"]["rel_type"] == "m.replace")
}

/// The fully read marker and a receipt of the configured kind, both on `event`.
fn read_up_to(event: OwnedEventId, kind: ReceiptKind) -> Receipts {
    let marker = Receipts::new().fully_read_marker(event.clone());
    match kind {
        ReceiptKind::Public => marker.public_read_receipt(event),
        ReceiptKind::Private => marker.private_read_receipt(event),
    }
}

fn sdk_room(client: &Client, room: &RoomId) -> Result<Room, Error> {
    ruma::RoomId::parse(room.as_str())
        .ok()
        .and_then(|room| client.get_room(&room))
        .ok_or(Error::UnknownRoom)
}

/// The status line and the `warn` log, which the event loop writes for
/// every failure it passes to the core, get the brief error, without event
/// contents or room IDs; `debug` gets the full one.
pub(crate) fn report(to_core: &UnboundedSender<Msg>, what: &str, error: &Error) {
    report_brief(to_core, what, &error.brief(), error);
}

/// `report` for a message that could not be queued, as `Msg::SendFailed`,
/// so the core can put its draft back.
fn report_send(to_core: &UnboundedSender<Msg>, id: SendId, error: &Error) {
    let what = "Sending the message failed";
    report_send_brief(to_core, id, what, &error.brief(), error);
}

/// `report_send`, for an error that is not an `Error` and with what failed:
/// `brief` names no room and holds no event contents.
pub(crate) fn report_send_brief(
    to_core: &UnboundedSender<Msg>,
    id: SendId,
    what: &str,
    brief: &dyn Display,
    full: &dyn Display,
) {
    let error = logged(what, brief, full);
    let _ = to_core.send(Msg::SendFailed { id, error });
}

/// `report`, for an error that is not an `Error`: `brief` names no room and
/// holds no event contents.
pub(crate) fn report_brief(
    to_core: &UnboundedSender<Msg>,
    what: &str,
    brief: &dyn Display,
    full: &dyn Display,
) {
    let error = logged(what, brief, full);
    let _ = to_core.send(Msg::EffectFailed { error });
}

/// Logs the full failure to `debug` and returns the status line's text,
/// which the event loop logs to `warn`.
fn logged(what: &str, brief: &dyn Display, full: &dyn Display) -> String {
    debug!("{what}: {full}");
    format!("{what}: {brief}")
}

#[cfg(test)]
mod tests;
