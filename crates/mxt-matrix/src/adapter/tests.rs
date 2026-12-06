//! The send queue paths, `:join`, `:leave`, the timeline previews, the
//! link previews and the notification modes against a mock homeserver
//! (matrix-sdk's `MatrixMockServer` on 127.0.0.1): the effects run as
//! `Matrix::start` runs them, without the sync loop and the room list, and
//! the tests read what reaches the core.

use std::{
    collections::{HashSet, VecDeque},
    fs,
    time::Duration,
};

use matrix_sdk::{
    ruma::{
        self, event_id,
        events::secret_storage::key::{
            SecretStorageEncryptionAlgorithm, SecretStorageKeyEventContent,
            SecretStorageV1AesHmacSha2Properties,
        },
        owned_device_id,
        serde::Base64,
    },
    send_queue::{LocalEcho, LocalEchoContent},
    test_utils::mocks::MatrixMockServer,
};
use matrix_sdk_test::{JoinedRoomBuilder, event_factory::EventFactory};
use mxt_core::{
    effect::OutgoingKind,
    ids::TimelineId,
    mention::RenderedBody,
    timeline::{
        ItemRef, MessageContent, ReactionGroup, ReactionSender, SendState, TimelineDiff,
        TimelineEntry, TimelineItem, apply_diff,
    },
};
use tokio::time::timeout;
use wiremock::Request;

use super::*;
use crate::test_dir::TestDir;

mod join;
mod leave;
mod link_previews;
mod modes;
mod previews;
mod threads;

const ROOM: &str = "!room:example.org";
const ME: &str = "@alice:example.org";
/// The user's message in `ROOM`.
const SENT: &str = "$sent:example.org";
/// How long a test waits for each message of the adapter.
const WAIT: Duration = Duration::from_secs(10);

fn room() -> RoomId {
    RoomId::new(ROOM)
}

fn sent() -> ItemRef {
    ItemRef::Remote(EventId::new(SENT))
}

/// The adapter for the user's client of a mock homeserver; `start` opens
/// `ROOM`, which holds the user's message `SENT`.
struct Adapter {
    server: MatrixMockServer,
    client: Client,
    effects: UnboundedSender<MatrixEffect>,
    core: Core,
    _tasks: JoinSet<()>,
}

impl Adapter {
    async fn start() -> Adapter {
        Adapter::start_with(PREVIEW_TIMEOUT, true).await
    }

    /// `start`, with `preview_timeout` as the time a timeline preview's
    /// fetch may take, and `link_previews` as `ui.timeline.link_previews`.
    async fn start_with(preview_timeout: Duration, link_previews: bool) -> Adapter {
        let mut adapter = Adapter::without_rooms_with(preview_timeout, link_previews).await;
        let me = ruma::UserId::parse(ME).unwrap();
        let event = ruma::EventId::parse(SENT).unwrap();
        let message = EventFactory::new()
            .text_msg("hello")
            .sender(&me)
            .event_id(&event);
        let room_id = ruma::RoomId::parse(ROOM).unwrap();
        let joined = JoinedRoomBuilder::new(&room_id).add_timeline_event(message);
        adapter.server.sync_room(&adapter.client, joined).await;
        adapter.effect(MatrixEffect::SubscribeTimeline(room()));
        adapter
            .core
            .until("the timeline", |entries| item(entries, &sent()).is_some())
            .await;
        adapter
    }

    /// The adapter of a client that knows no room yet.
    async fn without_rooms() -> Adapter {
        Adapter::without_rooms_with(PREVIEW_TIMEOUT, true).await
    }

    /// `without_rooms`, with `preview_timeout` as the time a timeline
    /// preview's fetch may take, and `link_previews` as
    /// `ui.timeline.link_previews`.
    async fn without_rooms_with(preview_timeout: Duration, link_previews: bool) -> Adapter {
        let server = MatrixMockServer::new().await;
        let me = ruma::UserId::parse(ME).unwrap();
        let client = server
            .client_builder()
            // The access token the mocks expect.
            .logged_in_with_token("1234".to_owned(), me, owned_device_id!("DEVICE"))
            // The mock homeserver speaks plain HTTP. Otherwise building the
            // HTTP client loads the system's CA certificates, which fails on
            // hosts without any.
            .on_builder(|builder| builder.disable_ssl_verification())
            .build()
            .await;
        server.mock_room_state_encryption().plain().mount().await;
        // As `SyncLoop::start` does, so the event cache has the messages, as
        // an edit's target.
        client.event_cache().subscribe().unwrap();

        let (to_core, from_adapter) = mpsc::unbounded_channel();
        let (effects, queue) = mpsc::unbounded_channel();
        let settings = client.notification_settings().await;
        let files = Files {
            download_dir: PathBuf::new(),
            home: PathBuf::new(),
            preview_timeout,
        };
        let mut tasks = JoinSet::new();
        spawn_send_paths(
            &mut tasks,
            client.clone(),
            settings,
            Options {
                receipts: ReceiptKind::Public,
                link_previews,
            },
            files,
            to_core,
            queue,
        );
        Adapter {
            server,
            client,
            effects,
            core: Core::new(from_adapter),
            _tasks: tasks,
        }
    }

    fn effect(&self, effect: MatrixEffect) {
        self.effects.send(effect).unwrap();
    }

    /// The requests in `ROOM`'s send queue.
    async fn queued(&self) -> Vec<LocalEcho> {
        let mut queues = self.client.send_queue().local_echoes().await.unwrap();
        let room = ruma::RoomId::parse(ROOM).unwrap();
        queues.remove(&room).unwrap_or_default()
    }

    /// The requests the server received whose path starts with `prefix`.
    async fn requests(&self, prefix: &str) -> Vec<Request> {
        let requests = self.server.server().received_requests().await.unwrap();
        requests
            .into_iter()
            .filter(|request| request.url.path().starts_with(prefix))
            .collect()
    }
}

/// What the adapter sends to the core: the open room's entries and its
/// thread's, built as the core builds them, and the answers of sends and
/// the failures (see `report`).
struct Core {
    from_adapter: UnboundedReceiver<Msg>,
    /// The main timeline's.
    entries: Vec<TimelineEntry>,
    /// The thread's.
    thread: Vec<TimelineEntry>,
    /// Received and not applied yet, each with whether it is the thread's:
    /// `until` applies one at a time, so it sees every state of the
    /// entries.
    diffs: VecDeque<(bool, TimelineDiff)>,
    /// The timelines the diffs received so far were for.
    timelines: HashSet<TimelineId>,
    reports: VecDeque<Msg>,
}

impl Core {
    fn new(from_adapter: UnboundedReceiver<Msg>) -> Core {
        Core {
            from_adapter,
            entries: Vec::new(),
            thread: Vec::new(),
            diffs: VecDeque::new(),
            timelines: HashSet::new(),
            reports: VecDeque::new(),
        }
    }

    /// Applies the diffs until `done` holds for the main timeline's entries.
    async fn until(&mut self, what: &str, done: impl Fn(&[TimelineEntry]) -> bool) {
        self.until_in(false, what, done).await;
    }

    /// Applies the diffs until `done` holds for the thread's entries.
    async fn until_thread(&mut self, what: &str, done: impl Fn(&[TimelineEntry]) -> bool) {
        self.until_in(true, what, done).await;
    }

    async fn until_in(
        &mut self,
        thread: bool,
        what: &str,
        done: impl Fn(&[TimelineEntry]) -> bool,
    ) {
        while !done(if thread { &self.thread } else { &self.entries }) {
            match self.diffs.pop_front() {
                Some((true, diff)) => apply_diff(&mut self.thread, diff),
                Some((false, diff)) => apply_diff(&mut self.entries, diff),
                None => self.receive(what).await,
            }
        }
    }

    /// The next answer of a send, of a pagination, of a recovery, of a
    /// `:join` or a `FindRoom`, of `LocateEvent` or of `FetchPreview`, or
    /// report of a failure (`SendQueued`, `SendFailed`, `PaginationDone`,
    /// `PaginationFailed`, `Recovered`, `Joined`, `NoDirectMessage`,
    /// `NotJoined`, `EventLocated`, `LocateFailed`, `PreviewFetched`,
    /// `PreviewFailed`, `RoomModeChanged`, `EffectFailed`); other messages
    /// are skipped.
    async fn report(&mut self) -> Msg {
        loop {
            if let Some(report) = self.reports.pop_front() {
                return report;
            }
            self.receive("a report").await;
        }
    }

    async fn receive(&mut self, what: &str) {
        match timeout(WAIT, self.from_adapter.recv()).await {
            Ok(Some(Msg::Timeline { timeline, diffs })) => {
                let thread = timeline.thread.is_some();
                self.timelines.insert(timeline);
                self.diffs
                    .extend(diffs.into_iter().map(|diff| (thread, diff)));
            }
            Ok(Some(
                report @ (Msg::SendQueued { .. }
                | Msg::SendFailed { .. }
                | Msg::PaginationDone { .. }
                | Msg::PaginationFailed { .. }
                | Msg::Recovered
                | Msg::Joined { .. }
                | Msg::NoDirectMessage { .. }
                | Msg::NotJoined { .. }
                | Msg::EventLocated { .. }
                | Msg::LocateFailed { .. }
                | Msg::PreviewFetched { .. }
                | Msg::PreviewFailed { .. }
                | Msg::RoomModeChanged { .. }
                | Msg::EffectFailed { .. }),
            )) => self.reports.push_back(report),
            Ok(Some(_)) => {}
            Ok(None) => panic!("the adapter stopped while waiting for {what}"),
            Err(_) => panic!("waited {WAIT:?} for {what}"),
        }
    }
}

fn item<'a>(entries: &'a [TimelineEntry], id: &ItemRef) -> Option<&'a TimelineItem> {
    entries.iter().find_map(|entry| match entry {
        TimelineEntry::Item(item) if item.id == *id => Some(item),
        _ => None,
    })
}

/// The keys of the reactions to `SENT`.
fn reactions(entries: &[TimelineEntry]) -> Vec<&str> {
    item(entries, &sent()).map_or_else(Vec::new, |item| {
        item.reactions
            .iter()
            .map(|group| group.key.as_str())
            .collect()
    })
}

fn edit_of_sent(text: &str) -> Outgoing {
    Outgoing {
        body: RenderedBody {
            plain: text.to_owned(),
            markdown: text.to_owned(),
            user_ids: Vec::new(),
        },
        kind: OutgoingKind::Edit { target: sent() },
    }
}

#[tokio::test]
async fn a_refused_edit_of_a_sent_message_answers_its_send_with_send_failed() {
    let mut adapter = Adapter::start().await;
    adapter
        .server
        .mock_room_send()
        .error_too_large()
        .mock_once()
        .mount()
        .await;

    let id = SendId::new(1);
    let message = edit_of_sent("fixed");
    adapter.effect(MatrixEffect::Send {
        timeline: TimelineId::main(room()),
        id,
        message,
    });

    match adapter.core.report().await {
        Msg::SendFailed { id: failed, error } => {
            assert_eq!(failed, id);
            assert!(error.starts_with("Editing the message failed: "), "{error}");
        }
        other => panic!("not the answer of the send: {other:?}"),
    }
    // Dropped, so it does not hold back the room's later requests.
    assert!(adapter.queued().await.is_empty());
}

#[tokio::test]
async fn an_edit_of_a_sent_message_is_answered_with_send_queued_once_sent() {
    let mut adapter = Adapter::start().await;
    adapter
        .server
        .mock_room_send()
        .ok(event_id!("$edit:example.org"))
        .mock_once()
        .mount()
        .await;

    let id = SendId::new(1);
    let message = edit_of_sent("fixed");
    adapter.effect(MatrixEffect::Send {
        timeline: TimelineId::main(room()),
        id,
        message,
    });

    assert_eq!(adapter.core.report().await, Msg::SendQueued { id });
    // Answered once it left the send queue, not when it was queued.
    assert!(adapter.queued().await.is_empty());
}

#[tokio::test]
async fn a_refused_upload_stays_as_a_failed_echo_and_is_reported() {
    let mut adapter = Adapter::start().await;
    let server = &adapter.server;
    server
        .mock_authenticated_media_config()
        .ok_default()
        .mount()
        .await;
    server
        .mock_upload()
        .error_too_large()
        .mock_once()
        .mount()
        .await;
    let dir = TestDir::new("refused-upload");
    let path = dir.join("notes.txt");
    fs::write(&path, "notes").unwrap();

    adapter.effect(MatrixEffect::Upload {
        timeline: TimelineId::main(room()),
        path: path.to_string_lossy().into_owned(),
    });

    match adapter.core.report().await {
        Msg::EffectFailed { error } => {
            assert!(error.starts_with("Uploading the file failed: "), "{error}");
        }
        other => panic!("not a status: {other:?}"),
    }
    // It waits in the send queue for `message.resend` or its deletion.
    let queued = adapter.queued().await;
    assert!(
        matches!(
            queued.as_slice(),
            [LocalEcho {
                content: LocalEchoContent::Event {
                    send_error: Some(_),
                    ..
                },
                ..
            }]
        ),
        "{queued:?}"
    );
    adapter
        .core
        .until("the failed echo", |entries| {
            entries.iter().any(|entry| {
                matches!(entry, TimelineEntry::Item(TimelineItem {
                    content: MessageContent::File { name, .. },
                    send_state: Some(SendState::Failed { .. }),
                    ..
                }) if name == "notes.txt")
            })
        })
        .await;
}

#[tokio::test]
async fn a_refused_reaction_is_dropped_from_the_timeline_and_reported() {
    let mut adapter = Adapter::start().await;
    adapter
        .server
        .mock_room_send()
        .error_too_large()
        .mock_once()
        .mount()
        .await;

    adapter.effect(MatrixEffect::ToggleReaction {
        room: room(),
        item: sent(),
        key: "👍".to_owned(),
    });

    adapter
        .core
        .until("the reaction", |entries| reactions(entries) == ["👍"])
        .await;
    match adapter.core.report().await {
        Msg::EffectFailed { error } => assert!(error.starts_with("Reacting failed: "), "{error}"),
        other => panic!("not a status: {other:?}"),
    }
    adapter
        .core
        .until("the reaction's removal", |entries| {
            reactions(entries).is_empty()
        })
        .await;
    assert!(adapter.queued().await.is_empty());
}

/// Applies the diffs up to the first state in which `n` reactions to
/// `SENT` are shown, and returns them.
async fn reacted_by(core: &mut Core, n: usize) -> Vec<ReactionGroup> {
    let what = format!("{n} reactions");
    let shown = |entries: &[TimelineEntry]| {
        item(entries, &sent()).is_some_and(|item| {
            item.reactions
                .iter()
                .map(ReactionGroup::count)
                .sum::<usize>()
                == n
        })
    };
    core.until(&what, shown).await;
    item(&core.entries, &sent()).unwrap().reactions.clone()
}

/// The senders of a message's reactions, oldest first, with the display
/// names their member events in the store give, read before the batch that
/// carries the reactions is converted: a member event synced with the
/// reaction names its sender from the first diff on, and one that reaches
/// the store later names them in the item's next diff. The user's own
/// reaction has no name, since the core shows it as the user's.
#[tokio::test]
async fn reactions_carry_the_names_the_store_has_when_their_diff_comes() {
    let mut adapter = Adapter::start().await;
    let f = EventFactory::new();
    let me = ruma::UserId::parse(ME).unwrap();
    let bob = ruma::UserId::parse("@bob:example.org").unwrap();
    let carol = ruma::UserId::parse("@carol:example.org").unwrap();
    let room_id = ruma::RoomId::parse(ROOM).unwrap();
    let event = ruma::EventId::parse(SENT).unwrap();
    let sender = |user: &ruma::UserId, name: Option<&str>| ReactionSender {
        user: UserId::new(user.as_str()),
        name: name.map(Into::into),
    };
    let thumbs_up = |senders, mine| ReactionGroup {
        key: "👍".into(),
        senders,
        mine,
    };

    // The store has a sync's member events before the timeline gets its
    // reactions.
    let bob_reacts = JoinedRoomBuilder::new(&room_id)
        .add_state_event(f.member(&me).display_name("Alice"))
        .add_state_event(f.member(&bob).display_name("Bob"))
        .add_timeline_event(f.reaction(&event, "👍").sender(&bob));
    adapter.server.sync_room(&adapter.client, bob_reacts).await;
    let bob_named = sender(&bob, Some("Bob"));
    assert_eq!(
        reacted_by(&mut adapter.core, 1).await,
        [thumbs_up(vec![bob_named.clone()], false)]
    );

    let carol_reacts = JoinedRoomBuilder::new(&room_id)
        .add_timeline_event(f.reaction(&event, "👍").sender(&carol));
    adapter
        .server
        .sync_room(&adapter.client, carol_reacts)
        .await;
    assert_eq!(
        reacted_by(&mut adapter.core, 2).await,
        [thumbs_up(
            vec![bob_named.clone(), sender(&carol, None)],
            false
        )]
    );

    // Carol's member event, with the next change to the item.
    let carol_joins = JoinedRoomBuilder::new(&room_id)
        .add_state_event(f.member(&carol).display_name("Carol"))
        .add_timeline_event(f.reaction(&event, "👍").sender(&me));
    adapter.server.sync_room(&adapter.client, carol_joins).await;
    let all = vec![bob_named, sender(&carol, Some("Carol")), sender(&me, None)];
    assert_eq!(
        reacted_by(&mut adapter.core, 3).await,
        [thumbs_up(all, true)]
    );
}

/// The adapter, and secret storage with the key description of
/// matrix-sdk's mock examples, which `EXAMPLE_RECOVERY_KEY` opens.
async fn with_secret_storage() -> Adapter {
    let adapter = Adapter::start().await;
    let me = ruma::UserId::parse(ME).unwrap();
    let server = &adapter.server;
    server
        .mock_get_default_secret_storage_key()
        .ok(&me, "abc")
        .mount()
        .await;
    let properties = SecretStorageV1AesHmacSha2Properties::new(
        Some(Base64::parse("xv5b6/p3ExEw++wTyfSHEg==").unwrap()),
        Some(Base64::parse("ujBBbXahnTAMkmPUX2/0+VTfUh63pGyVRuBcDMgmJC8=").unwrap()),
    );
    let description = SecretStorageKeyEventContent::new(
        "abc".to_owned(),
        SecretStorageEncryptionAlgorithm::V1AesHmacSha2(properties),
    );
    server
        .mock_get_secret_storage_key()
        .ok(&me, &description)
        .mount()
        .await;
    adapter
}

/// The recovery key of the doc example of matrix-sdk's
/// `mock_get_secret_storage_key`.
const EXAMPLE_RECOVERY_KEY: &str = "EsTj 3yST y93F SLpB jJsz eAXc 2XzA ygD3 w69H fGaN TKBj jXEd";

const WRONG_KEY: &str = "Recovery failed: the recovery key is wrong";

/// The status line's text of the failure that answers `key`.
async fn recovery_failure(adapter: &mut Adapter, key: &str) -> String {
    adapter.effect(MatrixEffect::Recover(key.to_owned().into()));
    match adapter.core.report().await {
        Msg::EffectFailed { error } => error,
        other => panic!("not a failure: {other:?}"),
    }
}

#[tokio::test]
async fn a_wrong_recovery_key_is_reported_without_any_of_the_key() {
    let mut adapter = with_secret_storage().await;
    // The SDK's errors would show the first two bytes of the first key
    // (`[10, 50]`, not the prefix of a recovery key) and the `+` of the
    // second.
    for key in [
        "2222 2222 2222 2222 2222 2222 2222 2222 2222 2222 2222 2222",
        "made+up",
    ] {
        assert_eq!(recovery_failure(&mut adapter, key).await, WRONG_KEY);
    }
}

#[tokio::test]
async fn a_failure_after_the_right_recovery_key_is_not_a_wrong_key() {
    let mut adapter = with_secret_storage().await;
    // The key opens the secret storage; importing the secrets fails next,
    // since the mock homeserver has none.
    let error = recovery_failure(&mut adapter, EXAMPLE_RECOVERY_KEY).await;
    assert_ne!(error, WRONG_KEY);
}
