//! Local session persistence (`0600`) and HTTP API client helpers.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use shared::{
    ArcadeGame, BbsPostDto, ClaimHandleRequest, ClaimHandleResponse, CreateBbsPostRequest,
    LeaderboardResponse, MinesweeperPreset,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredSession {
    pub server_url: String,
    pub handle: String,
    pub token: String,
}

/// Default local session file path (`$XDG_CONFIG_HOME/tu/session.json` or `~/.config/tu/session.json`).
pub fn default_session_path() -> PathBuf {
    if let Some(cfg) = std::env::var_os("XDG_CONFIG_HOME")
        && !cfg.is_empty()
    {
        return PathBuf::from(cfg).join("tu").join("session.json");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join(".config")
            .join("tu")
            .join("session.json");
    }
    PathBuf::from(".tu-session.json")
}

/// Load a saved session matching `server_url`, if present.
pub fn load_session(path: &Path, server_url: &str) -> Option<StoredSession> {
    let raw = std::fs::read_to_string(path).ok()?;
    let session: StoredSession = serde_json::from_str(&raw).ok()?;
    if session.server_url == server_url && !session.token.is_empty() {
        Some(session)
    } else {
        None
    }
}

/// Persist session credentials with owner-only (`0600`) permissions.
pub fn save_session(path: &Path, session: &StoredSession) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(session)?;
    std::fs::write(path, json + "\n")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Convert an HTTP base URL (`http://...` or `https://...`) to its WebSocket endpoint.
pub fn http_to_ws_url(http_base: &str) -> String {
    let trimmed = http_base.trim_end_matches('/');
    if let Some(rest) = trimmed.strip_prefix("https://") {
        format!("wss://{rest}/ws")
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("ws://{rest}/ws")
    } else {
        format!("ws://{trimmed}/ws")
    }
}

/// Thin async HTTP client for handle claim, Clubhouse BBS, and arcade leaderboards.
#[derive(Debug, Clone)]
pub struct ApiClient {
    http: reqwest::Client,
    base_url: String,
}

impl ApiClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            http: reqwest::Client::new(),
            base_url: base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    pub async fn claim_handle(&self, handle: &str) -> Result<ClaimHandleResponse, String> {
        let res = self
            .http
            .post(format!("{}/api/auth/claim", self.base_url))
            .json(&ClaimHandleRequest {
                handle: handle.to_owned(),
            })
            .send()
            .await
            .map_err(|e| format!("Could not reach server: {e}"))?;

        if res.status().is_success() {
            res.json::<ClaimHandleResponse>()
                .await
                .map_err(|e| format!("Invalid server response: {e}"))
        } else {
            let err_body = res
                .json::<serde_json::Value>()
                .await
                .ok()
                .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_owned))
                .unwrap_or_else(|| "Handle claim rejected.".to_owned());
            Err(err_body)
        }
    }

    pub async fn fetch_bbs(&self) -> Result<Vec<BbsPostDto>, String> {
        let res = self
            .http
            .get(format!("{}/api/bbs", self.base_url))
            .send()
            .await
            .map_err(|e| format!("BBS fetch failed: {e}"))?;
        res.json::<Vec<BbsPostDto>>()
            .await
            .map_err(|e| format!("Invalid BBS payload: {e}"))
    }

    pub async fn create_bbs_post(
        &self,
        token: &str,
        title: &str,
        body: &str,
    ) -> Result<BbsPostDto, String> {
        let res = self
            .http
            .post(format!("{}/api/bbs", self.base_url))
            .bearer_auth(token)
            .json(&CreateBbsPostRequest {
                title: title.to_owned(),
                body: body.to_owned(),
            })
            .send()
            .await
            .map_err(|e| format!("BBS post failed: {e}"))?;
        if res.status().is_success() {
            res.json::<BbsPostDto>()
                .await
                .map_err(|e| format!("Invalid BBS response: {e}"))
        } else {
            let err_body = res
                .json::<serde_json::Value>()
                .await
                .ok()
                .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_owned))
                .unwrap_or_else(|| "Could not post to BBS.".to_owned());
            Err(err_body)
        }
    }

    pub async fn fetch_leaderboard(
        &self,
        game: ArcadeGame,
        preset: MinesweeperPreset,
    ) -> Result<LeaderboardResponse, String> {
        let url = match game {
            ArcadeGame::Game2048 => format!("{}/api/arcade/leaderboard?game=2048", self.base_url),
            ArcadeGame::Minesweeper => format!(
                "{}/api/arcade/leaderboard?game=minesweeper&variant={}",
                self.base_url,
                preset.as_str()
            ),
        };
        let res = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| format!("Leaderboard fetch failed: {e}"))?;
        res.json::<LeaderboardResponse>()
            .await
            .map_err(|e| format!("Invalid leaderboard payload: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_and_load_session_roundtrip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("session.json");
        let sess = StoredSession {
            server_url: "http://127.0.0.1:8080".to_owned(),
            handle: "kenny".to_owned(),
            token: "abc123".to_owned(),
        };
        save_session(&path, &sess).expect("save");
        assert_eq!(load_session(&path, "http://127.0.0.1:8080"), Some(sess));
        assert_eq!(load_session(&path, "https://other.host"), None);
    }

    #[test]
    fn http_to_ws_url_maps_schemes() {
        assert_eq!(
            http_to_ws_url("https://tu.example.com/"),
            "wss://tu.example.com/ws"
        );
        assert_eq!(
            http_to_ws_url("http://127.0.0.1:8080"),
            "ws://127.0.0.1:8080/ws"
        );
    }
}
