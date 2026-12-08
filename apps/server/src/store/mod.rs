//! PostgreSQL persistence layer behind a clean repository boundary (ADR-013).

use std::str::FromStr;
use std::time::Duration;

use rand::RngCore;
use sha2::{Digest, Sha256};
use shared::{
    ArcadeGame, BAILOUT_COOLDOWN_SECS, BAILOUT_CREDIT_BALANCE, BbsPostDto, ChatChannel,
    ChatMessage, DEFAULT_WALLET_BALANCE, LeaderboardEntryDto, RoomId, UserProfile,
};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{PgPool, Row};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("handle '{0}' is already taken")]
    HandleTaken(String),
    #[error("insufficient balance")]
    InsufficientBalance,
    #[error("bailout is only available when balance is 0")]
    BailoutNotEligible,
    #[error("bailout cooldown active ({0}s remaining)")]
    BailoutCooldown(i64),
    #[error("user not found")]
    UserNotFound,
    #[error("invalid schema identifier: {0}")]
    InvalidSchema(String),
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
}

/// Repository owning the PostgreSQL connection pool.
#[derive(Debug, Clone)]
pub struct Store {
    pool: PgPool,
}

impl Store {
    /// Connect to PostgreSQL using `database_url` (default `public` schema) and apply schema DDL.
    pub async fn connect_url(database_url: &str) -> Result<Self, StoreError> {
        Self::connect_url_with_schema(database_url, None).await
    }

    /// Connect to PostgreSQL using `database_url`, optionally isolating all tables into `schema`.
    ///
    /// If `schema` is `Some`, it is created if missing and pinned via PostgreSQL's `search_path`
    /// connection option so every pooled connection operates exclusively inside that schema.
    pub async fn connect_url_with_schema(
        database_url: &str,
        schema: Option<&str>,
    ) -> Result<Self, StoreError> {
        let mut opts = PgConnectOptions::from_str(database_url)?;

        if let Some(schema_name) = schema {
            validate_schema_name(schema_name)?;
            // Ensure schema exists using a short-lived bootstrap connection before pinning search_path.
            let bootstrap = PgPoolOptions::new()
                .max_connections(1)
                .acquire_timeout(Duration::from_secs(10))
                .connect_with(opts.clone())
                .await?;
            sqlx::query(&format!("CREATE SCHEMA IF NOT EXISTS \"{schema_name}\""))
                .execute(&bootstrap)
                .await?;
            bootstrap.close().await;

            opts = opts.options([("search_path", schema_name)]);
        }

        let pool = PgPoolOptions::new()
            .max_connections(10)
            .acquire_timeout(Duration::from_secs(10))
            .connect_with(opts)
            .await?;

        let store = Self { pool };
        store.migrate().await?;
        Ok(store)
    }

    /// Drop an isolated schema (primarily for deterministic parallel test cleanup).
    pub async fn drop_schema(database_url: &str, schema_name: &str) -> Result<(), StoreError> {
        validate_schema_name(schema_name)?;
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_secs(10))
            .connect(database_url)
            .await?;
        sqlx::query(&format!("DROP SCHEMA IF EXISTS \"{schema_name}\" CASCADE"))
            .execute(&pool)
            .await?;
        pool.close().await;
        Ok(())
    }

    async fn migrate(&self) -> Result<(), StoreError> {
        const STATEMENTS: &[&str] = &[
            r#"
            CREATE TABLE IF NOT EXISTS users (
                id TEXT PRIMARY KEY,
                handle TEXT NOT NULL UNIQUE,
                wallet_balance BIGINT NOT NULL,
                last_bailout_at BIGINT,
                created_at BIGINT NOT NULL
            )
            "#,
            r#"
            CREATE TABLE IF NOT EXISTS sessions (
                token_hash TEXT PRIMARY KEY,
                user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                created_at BIGINT NOT NULL
            )
            "#,
            "CREATE INDEX IF NOT EXISTS idx_sessions_user ON sessions(user_id)",
            r#"
            CREATE TABLE IF NOT EXISTS chat_messages (
                id BIGSERIAL PRIMARY KEY,
                room TEXT NOT NULL,
                author_handle TEXT NOT NULL,
                text TEXT NOT NULL,
                created_at BIGINT NOT NULL
            )
            "#,
            "CREATE INDEX IF NOT EXISTS idx_chat_room_id ON chat_messages(room, id DESC)",
            r#"
            CREATE TABLE IF NOT EXISTS arcade_scores (
                id BIGSERIAL PRIMARY KEY,
                game TEXT NOT NULL,
                variant TEXT NOT NULL,
                user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                score BIGINT NOT NULL,
                achieved_at BIGINT NOT NULL
            )
            "#,
            "CREATE INDEX IF NOT EXISTS idx_arcade_scores_lookup ON arcade_scores(game, variant, score)",
            r#"
            CREATE TABLE IF NOT EXISTS bbs_posts (
                id BIGSERIAL PRIMARY KEY,
                user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                title TEXT NOT NULL,
                body TEXT NOT NULL,
                created_at BIGINT NOT NULL
            )
            "#,
            "CREATE INDEX IF NOT EXISTS idx_bbs_posts_id ON bbs_posts(id DESC)",
        ];

        for stmt in STATEMENTS {
            sqlx::query(stmt).execute(&self.pool).await?;
        }
        Ok(())
    }

    /// Hash a raw session token using SHA-256 hex for storage/lookup.
    pub fn hash_token(token: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(token.as_bytes());
        hex::encode(hasher.finalize())
    }

    /// Claim a new handle, mint a 256-bit opaque session token, and seed the default wallet.
    pub async fn claim_handle(
        &self,
        handle: &str,
        now_unix: i64,
    ) -> Result<(String, UserProfile), StoreError> {
        let user_id = Uuid::new_v4().to_string();
        let mut raw_token = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut raw_token);
        let token = hex::encode(raw_token);
        let token_hash = Self::hash_token(&token);

        let mut tx = self.pool.begin().await?;

        let insert_user = sqlx::query(
            "INSERT INTO users (id, handle, wallet_balance, created_at) VALUES ($1, $2, $3, $4)",
        )
        .bind(&user_id)
        .bind(handle)
        .bind(DEFAULT_WALLET_BALANCE)
        .bind(now_unix)
        .execute(&mut *tx)
        .await;

        if let Err(err) = insert_user {
            if is_unique_violation(&err) {
                return Err(StoreError::HandleTaken(handle.to_owned()));
            }
            return Err(StoreError::Db(err));
        }

        sqlx::query("INSERT INTO sessions (token_hash, user_id, created_at) VALUES ($1, $2, $3)")
            .bind(&token_hash)
            .bind(&user_id)
            .bind(now_unix)
            .execute(&mut *tx)
            .await?;

        tx.commit().await?;

        Ok((
            token,
            UserProfile {
                id: user_id,
                handle: handle.to_owned(),
                balance: DEFAULT_WALLET_BALANCE,
            },
        ))
    }

    /// Resolve a raw opaque session token to its `UserProfile`.
    pub async fn authenticate_token(&self, token: &str) -> Result<Option<UserProfile>, StoreError> {
        let token_hash = Self::hash_token(token);
        let row = sqlx::query(
            r#"
            SELECT u.id, u.handle, u.wallet_balance
            FROM sessions s
            JOIN users u ON u.id = s.user_id
            WHERE s.token_hash = $1
            "#,
        )
        .bind(&token_hash)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(|r| UserProfile {
            id: r.get("id"),
            handle: r.get("handle"),
            balance: r.get("wallet_balance"),
        }))
    }

    /// Look up a user by ID.
    pub async fn get_user_by_id(&self, user_id: &str) -> Result<Option<UserProfile>, StoreError> {
        let row = sqlx::query("SELECT id, handle, wallet_balance FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&self.pool)
            .await?;

        Ok(row.map(|r| UserProfile {
            id: r.get("id"),
            handle: r.get("handle"),
            balance: r.get("wallet_balance"),
        }))
    }

    /// Atomically adjust a user's wallet balance, rejecting negative resulting balances.
    pub async fn adjust_wallet(&self, user_id: &str, delta: i64) -> Result<i64, StoreError> {
        let mut tx = self.pool.begin().await?;
        let row = sqlx::query("SELECT wallet_balance FROM users WHERE id = $1 FOR UPDATE")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await?;
        let Some(row) = row else {
            return Err(StoreError::UserNotFound);
        };
        let current: i64 = row.get("wallet_balance");
        let next = current
            .checked_add(delta)
            .ok_or(StoreError::InsufficientBalance)?;
        if next < 0 {
            return Err(StoreError::InsufficientBalance);
        }

        sqlx::query("UPDATE users SET wallet_balance = $1 WHERE id = $2")
            .bind(next)
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(next)
    }

    /// Grant the bailout floor (`100` credits) if balance is 0 and cooldown has elapsed.
    pub async fn try_bailout(&self, user_id: &str, now_unix: i64) -> Result<i64, StoreError> {
        let mut tx = self.pool.begin().await?;
        let row = sqlx::query(
            "SELECT wallet_balance, last_bailout_at FROM users WHERE id = $1 FOR UPDATE",
        )
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            return Err(StoreError::UserNotFound);
        };

        let balance: i64 = row.get("wallet_balance");
        if balance > 0 {
            return Err(StoreError::BailoutNotEligible);
        }
        let last_bailout: Option<i64> = row.get("last_bailout_at");
        if let Some(prev) = last_bailout {
            let elapsed = now_unix.saturating_sub(prev);
            if elapsed < BAILOUT_COOLDOWN_SECS {
                return Err(StoreError::BailoutCooldown(BAILOUT_COOLDOWN_SECS - elapsed));
            }
        }

        sqlx::query("UPDATE users SET wallet_balance = $1, last_bailout_at = $2 WHERE id = $3")
            .bind(BAILOUT_CREDIT_BALANCE)
            .bind(now_unix)
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(BAILOUT_CREDIT_BALANCE)
    }

    /// Persist a `room` chat message.
    pub async fn append_room_chat(
        &self,
        room: RoomId,
        author_handle: &str,
        text: &str,
        created_at: i64,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO chat_messages (room, author_handle, text, created_at) VALUES ($1, $2, $3, $4)",
        )
        .bind(room.as_str())
        .bind(author_handle)
        .bind(text)
        .bind(created_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Fetch the last `limit` `room` chat messages in chronological (oldest -> newest) order.
    pub async fn recent_room_chat(
        &self,
        room: RoomId,
        limit: usize,
    ) -> Result<Vec<ChatMessage>, StoreError> {
        let rows = sqlx::query(
            r#"
            SELECT author_handle, text, created_at
            FROM chat_messages
            WHERE room = $1
            ORDER BY id DESC
            LIMIT $2
            "#,
        )
        .bind(room.as_str())
        .bind(limit as i64)
        .fetch_all(&self.pool)
        .await?;

        let mut msgs: Vec<ChatMessage> = rows
            .into_iter()
            .map(|r| ChatMessage {
                from: r.get("author_handle"),
                channel: ChatChannel::Room,
                text: r.get("text"),
                at: r.get("created_at"),
            })
            .collect();
        msgs.reverse();
        Ok(msgs)
    }

    /// Record a completed server-authoritative Arcade score.
    pub async fn record_arcade_score(
        &self,
        game: ArcadeGame,
        variant: &str,
        user_id: &str,
        score: i64,
        achieved_at: i64,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO arcade_scores (game, variant, user_id, score, achieved_at) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(game.as_str())
        .bind(variant)
        .bind(user_id)
        .bind(score)
        .bind(achieved_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Top `limit` leaderboard entries for a game + variant.
    ///
    /// For `2048`, higher scores rank first (`DESC`).
    /// For `minesweeper`, fewer moves rank first (`ASC`).
    pub async fn top_arcade_scores(
        &self,
        game: ArcadeGame,
        variant: &str,
        limit: i64,
    ) -> Result<Vec<LeaderboardEntryDto>, StoreError> {
        let query = match game {
            ArcadeGame::Game2048 => {
                r#"
                SELECT u.handle, MAX(a.score) AS best_score, MAX(a.achieved_at) AS achieved_at
                FROM arcade_scores a
                JOIN users u ON u.id = a.user_id
                WHERE a.game = $1 AND a.variant = $2
                GROUP BY a.user_id, u.handle
                ORDER BY best_score DESC, achieved_at ASC
                LIMIT $3
                "#
            }
            ArcadeGame::Minesweeper => {
                r#"
                SELECT u.handle, MIN(a.score) AS best_score, MIN(a.achieved_at) AS achieved_at
                FROM arcade_scores a
                JOIN users u ON u.id = a.user_id
                WHERE a.game = $1 AND a.variant = $2
                GROUP BY a.user_id, u.handle
                ORDER BY best_score ASC, achieved_at ASC
                LIMIT $3
                "#
            }
        };

        let rows = sqlx::query(query)
            .bind(game.as_str())
            .bind(variant)
            .bind(limit)
            .fetch_all(&self.pool)
            .await?;

        Ok(rows
            .into_iter()
            .map(|r| LeaderboardEntryDto {
                handle: r.get("handle"),
                score: r.get("best_score"),
                achieved_at: r.get("achieved_at"),
            })
            .collect())
    }

    /// Return a single user's personal best score for a game + variant.
    pub async fn user_best_arcade_score(
        &self,
        game: ArcadeGame,
        variant: &str,
        user_id: &str,
    ) -> Result<Option<i64>, StoreError> {
        let query = match game {
            ArcadeGame::Game2048 => {
                "SELECT MAX(score) AS best FROM arcade_scores WHERE game = $1 AND variant = $2 AND user_id = $3"
            }
            ArcadeGame::Minesweeper => {
                "SELECT MIN(score) AS best FROM arcade_scores WHERE game = $1 AND variant = $2 AND user_id = $3"
            }
        };
        let row = sqlx::query(query)
            .bind(game.as_str())
            .bind(variant)
            .bind(user_id)
            .fetch_one(&self.pool)
            .await?;
        Ok(row.get::<Option<i64>, _>("best"))
    }

    /// Create a new Clubhouse BBS post.
    pub async fn create_bbs_post(
        &self,
        user_id: &str,
        title: &str,
        body: &str,
        created_at: i64,
    ) -> Result<BbsPostDto, StoreError> {
        let row = sqlx::query(
            "INSERT INTO bbs_posts (user_id, title, body, created_at) VALUES ($1, $2, $3, $4) RETURNING id",
        )
        .bind(user_id)
        .bind(title)
        .bind(body)
        .bind(created_at)
        .fetch_one(&self.pool)
        .await?;

        let post_id: i64 = row.get("id");
        let user = self
            .get_user_by_id(user_id)
            .await?
            .ok_or(StoreError::UserNotFound)?;

        Ok(BbsPostDto {
            id: post_id,
            author: user.handle,
            title: title.to_owned(),
            body: body.to_owned(),
            created_at,
        })
    }

    /// List newest `limit` Clubhouse BBS posts.
    pub async fn list_bbs_posts(&self, limit: i64) -> Result<Vec<BbsPostDto>, StoreError> {
        let rows = sqlx::query(
            r#"
            SELECT p.id, u.handle AS author, p.title, p.body, p.created_at
            FROM bbs_posts p
            JOIN users u ON u.id = p.user_id
            ORDER BY p.id DESC
            LIMIT $1
            "#,
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| BbsPostDto {
                id: r.get("id"),
                author: r.get("author"),
                title: r.get("title"),
                body: r.get("body"),
                created_at: r.get("created_at"),
            })
            .collect())
    }
}

fn validate_schema_name(schema: &str) -> Result<(), StoreError> {
    let valid = !schema.is_empty()
        && schema.len() <= 63
        && schema
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && schema
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b == b'_');
    if !valid {
        return Err(StoreError::InvalidSchema(schema.to_owned()));
    }
    Ok(())
}

fn is_unique_violation(err: &sqlx::Error) -> bool {
    match err {
        sqlx::Error::Database(db_err) => db_err.is_unique_violation(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_database_url() -> String {
        std::env::var("TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| {
                "postgres://postgres:postgres@127.0.0.1:5432/terminal_united".to_owned()
            })
    }

    struct TestDb {
        url: String,
        schema: String,
        store: Store,
    }

    impl TestDb {
        async fn new() -> Self {
            let url = test_database_url();
            let schema = format!("tu_test_{}", Uuid::new_v4().simple());
            let store = Store::connect_url_with_schema(&url, Some(&schema))
                .await
                .expect("connect test postgres (start via `docker compose up -d postgres`)");
            Self { url, schema, store }
        }

        async fn cleanup(self) {
            self.store.pool.close().await;
            Store::drop_schema(&self.url, &self.schema)
                .await
                .expect("drop test schema");
        }
    }

    #[tokio::test]
    async fn claim_handle_and_authenticate_roundtrip() {
        let db = TestDb::new().await;
        let (token, user) = db.store.claim_handle("kenny", 1_000).await.expect("claim");
        assert_eq!(user.handle, "kenny");
        assert_eq!(user.balance, DEFAULT_WALLET_BALANCE);

        let authed = db
            .store
            .authenticate_token(&token)
            .await
            .expect("auth")
            .expect("found");
        assert_eq!(authed, user);

        let dup = db.store.claim_handle("kenny", 1_001).await.unwrap_err();
        assert!(matches!(dup, StoreError::HandleTaken(h) if h == "kenny"));

        assert_eq!(
            db.store
                .authenticate_token("wrong-token")
                .await
                .expect("auth"),
            None
        );
        db.cleanup().await;
    }

    #[tokio::test]
    async fn wallet_adjustment_and_bailout_enforces_invariants() {
        let db = TestDb::new().await;
        let (_tok, user) = db.store.claim_handle("ada", 1_000).await.expect("claim");

        // Cannot go negative
        let err = db.store.adjust_wallet(&user.id, -501).await.unwrap_err();
        assert!(matches!(err, StoreError::InsufficientBalance));

        // Spend down to 0
        let bal = db.store.adjust_wallet(&user.id, -500).await.expect("spend");
        assert_eq!(bal, 0);

        // Bailout grants 100
        let bal = db
            .store
            .try_bailout(&user.id, 1_100)
            .await
            .expect("bailout");
        assert_eq!(bal, BAILOUT_CREDIT_BALANCE);

        // Spend back to 0 and immediately try bailout -> cooldown
        db.store.adjust_wallet(&user.id, -100).await.expect("spend");
        let err = db.store.try_bailout(&user.id, 1_200).await.unwrap_err();
        assert!(matches!(err, StoreError::BailoutCooldown(500)));

        // After cooldown expires, bailout succeeds again
        let bal = db
            .store
            .try_bailout(&user.id, 1_100 + BAILOUT_COOLDOWN_SECS)
            .await
            .expect("second bailout");
        assert_eq!(bal, BAILOUT_CREDIT_BALANCE);
        db.cleanup().await;
    }

    #[tokio::test]
    async fn chat_arcade_scores_and_bbs_persist_cleanly() {
        let db = TestDb::new().await;
        let (_t1, u1) = db.store.claim_handle("mira", 100).await.expect("u1");
        let (_t2, u2) = db.store.claim_handle("jo", 101).await.expect("u2");

        db.store
            .append_room_chat(RoomId::Plaza, "mira", "first", 10)
            .await
            .expect("chat1");
        db.store
            .append_room_chat(RoomId::Plaza, "jo", "second", 11)
            .await
            .expect("chat2");
        let tail = db
            .store
            .recent_room_chat(RoomId::Plaza, 50)
            .await
            .expect("tail");
        assert_eq!(tail.len(), 2);
        assert_eq!(tail[0].text, "first");
        assert_eq!(tail[1].text, "second");

        db.store
            .record_arcade_score(ArcadeGame::Game2048, "standard", &u1.id, 1024, 200)
            .await
            .expect("score1");
        db.store
            .record_arcade_score(ArcadeGame::Game2048, "standard", &u2.id, 2048, 201)
            .await
            .expect("score2");
        let board = db
            .store
            .top_arcade_scores(ArcadeGame::Game2048, "standard", 10)
            .await
            .expect("lb");
        assert_eq!(board[0].handle, "jo");
        assert_eq!(board[0].score, 2048);

        db.store
            .record_arcade_score(ArcadeGame::Minesweeper, "small", &u1.id, 18, 300)
            .await
            .expect("ms1");
        db.store
            .record_arcade_score(ArcadeGame::Minesweeper, "small", &u2.id, 12, 301)
            .await
            .expect("ms2");
        let ms_board = db
            .store
            .top_arcade_scores(ArcadeGame::Minesweeper, "small", 10)
            .await
            .expect("ms lb");
        assert_eq!(ms_board[0].handle, "jo");
        assert_eq!(ms_board[0].score, 12);

        let post = db
            .store
            .create_bbs_post(&u1.id, "Hello", "First note on the board", 400)
            .await
            .expect("post");
        assert_eq!(post.author, "mira");
        let posts = db.store.list_bbs_posts(10).await.expect("list");
        assert_eq!(posts.len(), 1);
        assert_eq!(posts[0].title, "Hello");
        db.cleanup().await;
    }
}
