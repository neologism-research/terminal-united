//! `tu hook` — reduces agent lifecycle hook payloads to coarse `Activity` and writes to local IPC.
//!
//! Privacy contract: prompts, tool inputs, file paths, commands, and diffs are discarded
//! inside `reduce_hook_payload` before anything leaves this process.
//! Reliability contract: `run_hook` must NEVER return a non-zero exit status to the agent.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};
use shared::{Activity, PresenceIpcEvent};

use crate::presence_ipc::default_socket_path;

/// Supported agent identifiers for `tu hook`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentKind {
    Claude,
    Codex,
    Generic,
}

impl AgentKind {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude-code" => Self::Claude,
            "codex" => Self::Codex,
            _ => Self::Generic,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Generic => "generic",
        }
    }
}

/// Reduce an arbitrary agent hook JSON payload to a single coarse `Activity`.
///
/// All sensitive fields (`prompt`, `tool_input`, `path`, `diff`, `message`, etc.)
/// are completely ignored and never inspected or stored.
pub fn reduce_hook_payload(agent: AgentKind, raw_stdin: &str) -> Activity {
    let trimmed = raw_stdin.trim();
    if trimmed.is_empty() {
        return Activity::Working;
    }

    let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
        return Activity::Working;
    };

    // 1. Direct coarse `activity` field (generic or custom hooks).
    if let Some(act) = val.get("activity").and_then(Value::as_str) {
        return match act.to_ascii_lowercase().as_str() {
            "working" | "busy" | "running" => Activity::Working,
            "blocked" | "waiting" | "approval" | "permission" => Activity::Blocked,
            "done" | "finished" | "complete" | "completed" => Activity::Done,
            "error" | "failed" => Activity::Error,
            "off" => Activity::Off,
            _ => Activity::Idle,
        };
    }

    // 2. Agent-specific lifecycle event name (`hook_event_name`, `event`, or `type`).
    let event = val
        .get("hook_event_name")
        .or_else(|| val.get("event"))
        .or_else(|| val.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();

    match agent {
        AgentKind::Claude => match event.as_str() {
            "permissionrequest" | "permission_request" => Activity::Blocked,
            "notification" => {
                let notif_type = val
                    .get("notification_type")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if notif_type.contains("permission") || notif_type.contains("elicitation") {
                    Activity::Blocked
                } else if notif_type.contains("idle") {
                    Activity::Idle
                } else {
                    Activity::Working
                }
            }
            "stop" | "subagentstop" | "subagent_stop" => Activity::Done,
            "sessionend" | "session_end" => Activity::Idle,
            "posttoolusefailure" | "post_tool_use_failure" => Activity::Error,
            "sessionstart" | "session_start" | "userpromptsubmit" | "user_prompt_submit"
            | "pretooluse" | "pre_tool_use" | "posttooluse" | "post_tool_use" => Activity::Working,
            _ => Activity::Working,
        },
        AgentKind::Codex => match event.as_str() {
            "approval-requested" | "approval_requested" | "permission_request" => Activity::Blocked,
            "agent-turn-complete" | "agent_turn_complete" | "turn-complete" | "stop" => {
                Activity::Done
            }
            "error" | "turn-failed" | "turn_failed" => Activity::Error,
            "session-end" | "session_end" => Activity::Idle,
            _ => Activity::Working,
        },
        AgentKind::Generic => match event.as_str() {
            "blocked" | "permission" | "approval" => Activity::Blocked,
            "done" | "stop" | "finished" => Activity::Done,
            "error" | "failed" => Activity::Error,
            "idle" | "end" => Activity::Idle,
            _ => Activity::Working,
        },
    }
}

/// Read stdin (bounded to 64 KiB), reduce to coarse `Activity`, and send over local Unix IPC.
///
/// Always returns cleanly without failing the caller even when `tu` is not running.
pub fn run_hook(agent_name: &str, explicit_state: Option<&str>, socket_override: Option<&Path>) {
    let agent = AgentKind::parse(agent_name);
    let activity = if let Some(s) = explicit_state {
        reduce_hook_payload(agent, &json!({ "activity": s }).to_string())
    } else {
        let mut buf = String::new();
        let _ = std::io::stdin().take(64 * 1024).read_to_string(&mut buf);
        reduce_hook_payload(agent, &buf)
    };

    let sock_path = socket_override
        .map(Path::to_path_buf)
        .unwrap_or_else(default_socket_path);
    let _ = send_presence_ipc(&sock_path, activity);
}

/// Write a single JSON line `{ "activity": "..." }\n` to the client's local Unix socket.
#[cfg(unix)]
pub fn send_presence_ipc(socket_path: &Path, activity: Activity) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::net::UnixStream;

    let mut stream = UnixStream::connect(socket_path)?;
    let _ = stream.set_write_timeout(Some(Duration::from_millis(150)));
    let payload = serde_json::to_string(&PresenceIpcEvent { activity })
        .unwrap_or_else(|_| r#"{"activity":"idle"}"#.to_owned());
    stream.write_all(payload.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()
}

#[cfg(not(unix))]
pub fn send_presence_ipc(_socket_path: &Path, _activity: Activity) -> std::io::Result<()> {
    Ok(())
}

/// Default settings path for Claude Code or Codex hook installation.
pub fn default_agent_config_path(agent: AgentKind) -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    match agent {
        AgentKind::Claude => Some(home.join(".claude").join("settings.json")),
        AgentKind::Codex => Some(home.join(".codex").join("hooks.json")),
        AgentKind::Generic => None,
    }
}

/// Opt-in, reversible hook installation: merges `tu hook --agent <name>` without overwriting existing hooks.
pub fn install_agent_hooks(config_path: &Path, agent: AgentKind) -> anyhow::Result<()> {
    let mut root: Value = if config_path.exists() {
        let content = std::fs::read_to_string(config_path)?;
        serde_json::from_str(&content)?
    } else {
        json!({})
    };

    let Some(obj) = root.as_object_mut() else {
        anyhow::bail!("agent config root is not a JSON object");
    };
    let hooks = obj
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("'hooks' field is not a JSON object"))?;

    let command = format!("tu hook --agent {}", agent.as_str());
    let events: &[&str] = match agent {
        AgentKind::Claude => &[
            "SessionStart",
            "UserPromptSubmit",
            "PreToolUse",
            "PermissionRequest",
            "Notification",
            "Stop",
            "SessionEnd",
        ],
        AgentKind::Codex => &["PreToolUse", "Notification", "Stop"],
        AgentKind::Generic => &["Stop"],
    };

    for &event in events {
        let list = hooks
            .entry(event)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or_else(|| anyhow::anyhow!("hook entry '{event}' is not an array"))?;

        let already_installed = list.iter().any(is_tu_hook_entry);
        if !already_installed {
            list.push(json!({
                "hooks": [{
                    "type": "command",
                    "command": command,
                }]
            }));
        }
    }

    if let Some(parent) = config_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(config_path, serde_json::to_string_pretty(&root)? + "\n")?;
    Ok(())
}

/// Remove only Terminal United's hook entries, preserving all user-configured hooks.
pub fn uninstall_agent_hooks(config_path: &Path) -> anyhow::Result<()> {
    if !config_path.exists() {
        return Ok(());
    }
    let content = std::fs::read_to_string(config_path)?;
    let mut root: Value = serde_json::from_str(&content)?;

    if let Some(hooks) = root.get_mut("hooks").and_then(Value::as_object_mut) {
        for entries in hooks.values_mut() {
            if let Some(arr) = entries.as_array_mut() {
                arr.retain(|entry| !is_tu_hook_entry(entry));
            }
        }
    }

    std::fs::write(config_path, serde_json::to_string_pretty(&root)? + "\n")?;
    Ok(())
}

fn is_tu_hook_entry(entry: &Value) -> bool {
    entry
        .get("hooks")
        .and_then(Value::as_array)
        .is_some_and(|arr| {
            arr.iter().any(|h| {
                h.get("command")
                    .and_then(Value::as_str)
                    .is_some_and(|cmd| cmd.starts_with("tu hook"))
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduces_claude_events_and_discards_sensitive_fields() {
        let payload = r#"{
            "hook_event_name": "PermissionRequest",
            "tool_name": "Bash",
            "tool_input": { "command": "rm -rf /secret/path" },
            "prompt": "super secret prompt"
        }"#;
        assert_eq!(
            reduce_hook_payload(AgentKind::Claude, payload),
            Activity::Blocked
        );

        let stop = r#"{"hook_event_name": "Stop", "transcript_path": "/tmp/secret.jsonl"}"#;
        assert_eq!(reduce_hook_payload(AgentKind::Claude, stop), Activity::Done);

        let tool = r#"{"hook_event_name": "PreToolUse"}"#;
        assert_eq!(
            reduce_hook_payload(AgentKind::Claude, tool),
            Activity::Working
        );
    }

    #[test]
    fn reduces_codex_and_generic_payloads() {
        assert_eq!(
            reduce_hook_payload(AgentKind::Codex, r#"{"event":"agent-turn-complete"}"#),
            Activity::Done
        );
        assert_eq!(
            reduce_hook_payload(AgentKind::Codex, r#"{"event":"approval-requested"}"#),
            Activity::Blocked
        );
        assert_eq!(
            reduce_hook_payload(AgentKind::Generic, r#"{"activity":"off"}"#),
            Activity::Off
        );
    }

    #[test]
    fn install_and_uninstall_hooks_preserves_existing_user_hooks() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cfg = dir.path().join("settings.json");
        std::fs::write(
            &cfg,
            r#"{
                "theme": "dark",
                "hooks": {
                    "Stop": [{"hooks": [{"type": "command", "command": "say done"}]}]
                }
            }"#,
        )
        .expect("write seed config");

        install_agent_hooks(&cfg, AgentKind::Claude).expect("install");
        // Idempotent second install does not duplicate entries
        install_agent_hooks(&cfg, AgentKind::Claude).expect("install again");

        let after_install: Value =
            serde_json::from_str(&std::fs::read_to_string(&cfg).expect("read")).expect("json");
        assert_eq!(after_install["theme"], "dark");
        let stop_entries = after_install["hooks"]["Stop"].as_array().expect("stop arr");
        assert_eq!(stop_entries.len(), 2);

        uninstall_agent_hooks(&cfg).expect("uninstall");
        let after_uninstall: Value =
            serde_json::from_str(&std::fs::read_to_string(&cfg).expect("read")).expect("json");
        let stop_entries = after_uninstall["hooks"]["Stop"]
            .as_array()
            .expect("stop arr");
        assert_eq!(stop_entries.len(), 1);
        assert_eq!(stop_entries[0]["hooks"][0]["command"], "say done");
    }
}
