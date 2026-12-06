//! `Leave` (design, "Leaving a room"): the SDK's leave of a joined room,
//! which nothing answers on success, since the room list's
//! `Msg::RoomRemoved` follows from the room info update; an `M_FORBIDDEN`
//! taken as left; and the failures that reach the status line.

use matrix_sdk::RoomState;
use serde_json::json;
use tokio::sync::mpsc::error::TryRecvError;
use wiremock::ResponseTemplate;

use super::*;

fn leave(room: &str) -> MatrixEffect {
    MatrixEffect::Leave {
        room: RoomId::new(room),
    }
}

impl Core {
    /// Whether nothing has reached the core yet, without waiting.
    fn nothing_received(&mut self) -> bool {
        matches!(self.from_adapter.try_recv(), Err(TryRecvError::Empty))
    }
}

/// The adapter with `ROOM` joined, and the room as the SDK has it.
async fn joined() -> (Adapter, Room) {
    let adapter = Adapter::without_rooms().await;
    let room_id = ruma::RoomId::parse(ROOM).unwrap();
    let room = adapter
        .server
        .sync_room(&adapter.client, JoinedRoomBuilder::new(&room_id))
        .await;
    assert_eq!(room.state(), RoomState::Joined);
    (adapter, room)
}

/// Sends `Leave` for `ROOM` and waits for the room info update that the
/// room list task turns into `Msg::RoomRemoved`.
async fn leave_until_updated(adapter: &Adapter) {
    let room_id = ruma::RoomId::parse(ROOM).unwrap();
    let mut updates = adapter.client.room_info_notable_update_receiver();
    adapter.effect(leave(ROOM));
    loop {
        let update = timeout(WAIT, updates.recv())
            .await
            .expect("a room info update")
            .unwrap();
        if update.room_id == room_id {
            return;
        }
    }
}

#[tokio::test]
async fn leave_sends_one_request_and_answers_nothing() {
    let (mut adapter, room) = joined().await;
    let room_id = ruma::RoomId::parse(ROOM).unwrap();
    adapter
        .server
        .mock_room_leave()
        .ok(&room_id)
        .expect(1)
        .mount()
        .await;
    leave_until_updated(&adapter).await;
    assert_eq!(room.state(), RoomState::Left);
    assert!(adapter.core.nothing_received());
    adapter.server.server().verify().await;
}

#[tokio::test]
async fn a_forbidden_leave_counts_as_left() {
    let (mut adapter, room) = joined().await;
    adapter
        .server
        .mock_room_leave()
        .forbidden()
        .expect(1)
        .mount()
        .await;
    leave_until_updated(&adapter).await;
    assert_eq!(room.state(), RoomState::Left);
    assert!(adapter.core.nothing_received());
    adapter.server.server().verify().await;
}

#[tokio::test]
async fn a_refused_leave_keeps_the_room_and_says_why() {
    let (mut adapter, room) = joined().await;
    // The test client does not retry.
    adapter
        .server
        .mock_room_leave()
        .respond_with(ResponseTemplate::new(500).set_body_json(json!({
            "errcode": "M_UNKNOWN",
            "error": "Refused",
        })))
        .expect(1)
        .mount()
        .await;
    adapter.effect(leave(ROOM));
    assert_eq!(
        adapter.core.report().await,
        Msg::EffectFailed {
            error: "Leaving the room failed: the homeserver answered 500 M_UNKNOWN".into(),
        }
    );
    assert_eq!(room.state(), RoomState::Joined);
}

#[tokio::test]
async fn leaving_an_unknown_room_says_so() {
    let mut adapter = Adapter::without_rooms().await;
    adapter
        .server
        .mock_room_leave()
        .ok(&ruma::RoomId::parse("!unknown:example.org").unwrap())
        .expect(0)
        .mount()
        .await;
    adapter.effect(leave("!unknown:example.org"));
    assert_eq!(
        adapter.core.report().await,
        Msg::EffectFailed {
            error: "Leaving the room failed: the room is not known to this client".into(),
        }
    );
}
