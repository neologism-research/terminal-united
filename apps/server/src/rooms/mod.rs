//! Authoritative room registry and Tokio actor handles.

pub mod actor;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use map_engine::WorldMaps;
use shared::{
    Activity, ArcadeAction, ArcadeGame, ChatChannel, Dir, MinesweeperPreset, RoomId, ServerMessage,
    UserProfile,
};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::store::Store;

/// Unique connection identifier assigned to each WebSocket session.
pub type ConnId = u64;

/// Bounded per-client outbound channel (drop-on-overflow protects rooms from slow clients).
pub type ClientTx = mpsc::Sender<ServerMessage>;

/// Messages sent from WebSocket handlers to a room actor.
#[derive(Debug)]
pub enum RoomCommand {
    Join {
        conn_id: ConnId,
        user: UserProfile,
        spawn: Option<String>,
        tx: ClientTx,
    },
    Leave {
        conn_id: ConnId,
    },
    Move {
        conn_id: ConnId,
        seq: u64,
        dir: Dir,
    },
    Chat {
        conn_id: ConnId,
        channel: ChatChannel,
        text: String,
    },
    Activity {
        conn_id: ConnId,
        state: Activity,
    },
    Interact {
        conn_id: ConnId,
    },
    // Casino intents (handled by the Casino actor so pane shortcuts work from any room)
    CasinoOpen {
        user_id: String,
        tx: ClientTx,
    },
    CasinoBet {
        user_id: String,
        amount: i64,
        tx: ClientTx,
    },
    CasinoHit {
        user_id: String,
        tx: ClientTx,
    },
    CasinoStand {
        user_id: String,
        tx: ClientTx,
    },
    CasinoTopUp {
        user_id: String,
        tx: ClientTx,
    },
    // Arcade intents (handled by the Arcade actor so pane shortcuts work from any room)
    ArcadeStart {
        user_id: String,
        game: ArcadeGame,
        preset: Option<MinesweeperPreset>,
        tx: ClientTx,
    },
    ArcadeAction {
        user_id: String,
        game: ArcadeGame,
        action: ArcadeAction,
        tx: ClientTx,
    },
}

/// Cloneable handle to one room actor.
#[derive(Debug, Clone)]
pub struct RoomHandle {
    pub id: RoomId,
    tx: mpsc::Sender<RoomCommand>,
    player_count: Arc<AtomicUsize>,
}

impl RoomHandle {
    pub async fn send(&self, cmd: RoomCommand) -> bool {
        self.tx.send(cmd).await.is_ok()
    }

    pub fn player_count(&self) -> usize {
        self.player_count.load(Ordering::Relaxed)
    }
}

/// Registry owning all Phase 1 room actors (`plaza` is always alive).
#[derive(Debug)]
pub struct RoomRegistry {
    rooms: BTreeMap<RoomId, RoomHandle>,
    tasks: tokio::sync::Mutex<Vec<JoinHandle<()>>>,
}

impl RoomRegistry {
    /// Spawn all Phase 1 room actors and hydrate persisted room chat tails from SQLite.
    pub async fn spawn_all(
        maps: &WorldMaps,
        store: Store,
        shutdown: CancellationToken,
    ) -> anyhow::Result<Self> {
        let mut rooms = BTreeMap::new();
        let mut tasks = Vec::new();

        for room_id in RoomId::ALL {
            let map = maps
                .get(room_id)
                .ok_or_else(|| anyhow::anyhow!("missing map for room {room_id:?}"))?
                .clone();

            let initial_chat = store
                .recent_room_chat(room_id, shared::ROOM_CHAT_TAIL_LIMIT)
                .await?;

            let (tx, rx) = mpsc::channel(512);
            let player_count = Arc::new(AtomicUsize::new(0));
            let actor =
                actor::RoomActor::new(map, store.clone(), initial_chat, Arc::clone(&player_count));
            let room_shutdown = shutdown.clone();
            let handle = tokio::spawn(async move {
                actor.run(rx, room_shutdown).await;
            });

            rooms.insert(
                room_id,
                RoomHandle {
                    id: room_id,
                    tx,
                    player_count,
                },
            );
            tasks.push(handle);
        }

        Ok(Self {
            rooms,
            tasks: tokio::sync::Mutex::new(tasks),
        })
    }

    pub fn get(&self, id: RoomId) -> Option<RoomHandle> {
        self.rooms.get(&id).cloned()
    }

    pub fn room_count(&self) -> usize {
        self.rooms.len()
    }

    pub fn total_players(&self) -> usize {
        self.rooms.values().map(RoomHandle::player_count).sum()
    }

    /// Wait for all room tasks to finish after `shutdown.cancel()`.
    pub async fn join_all(&self) {
        let mut guard = self.tasks.lock().await;
        for handle in guard.drain(..) {
            let _ = handle.await;
        }
    }
}
