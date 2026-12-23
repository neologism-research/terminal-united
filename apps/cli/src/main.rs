//! `tu` binary entry point: pane mode (default), `tu world`, and `tu hook`.

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use tu::hook::{
    AgentKind, default_agent_config_path, install_agent_hooks, run_hook, uninstall_agent_hooks,
};
use tu::{ClientConfig, run_tui};

#[derive(Debug, Parser)]
#[command(
    name = "tu",
    version,
    about = "Terminal United — a social terminal hangout that lives beside your coding agent."
)]
struct Cli {
    /// Server base URL (HTTP/HTTPS). Defaults to TU_SERVER_URL or https://tu.neologism.cc.
    #[arg(long, env = "TU_SERVER_URL", default_value = "https://tu.neologism.cc")]
    server: String,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Open Terminal United in fullscreen World mode.
    World,
    /// One-shot agent lifecycle hook (forwards coarse presence to local `tu` socket and exits 0).
    Hook {
        /// Agent name (`claude`, `codex`, or `generic`).
        #[arg(long, default_value = "generic")]
        agent: String,
        /// Optional explicit coarse state override (`working`, `blocked`, `idle`, `done`, `error`, `off`).
        #[arg(long)]
        state: Option<String>,
        /// Optional Unix socket path override.
        #[arg(long)]
        socket: Option<PathBuf>,
        #[command(subcommand)]
        action: Option<HookAction>,
    },
}

#[derive(Debug, Subcommand)]
enum HookAction {
    /// Opt-in install of `tu hook` into the agent's settings file (merges cleanly).
    Install {
        #[arg(long)]
        config: Option<PathBuf>,
    },
    /// Remove Terminal United's entries from the agent's settings file.
    Uninstall {
        #[arg(long)]
        config: Option<PathBuf>,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let cli = Cli::parse();

    match cli.command {
        None => {
            let cfg = ClientConfig::from_env(cli.server, false);
            run_tui(cfg).await
        }
        Some(Command::World) => {
            let cfg = ClientConfig::from_env(cli.server, true);
            run_tui(cfg).await
        }
        Some(Command::Hook {
            agent,
            state,
            socket,
            action,
        }) => {
            match action {
                None => {
                    // Never fail the calling agent (always exit 0).
                    run_hook(&agent, state.as_deref(), socket.as_deref());
                    Ok(())
                }
                Some(HookAction::Install { config }) => {
                    let kind = AgentKind::parse(&agent);
                    let path = config
                        .or_else(|| default_agent_config_path(kind))
                        .ok_or_else(|| {
                            anyhow::anyhow!("Specify --config <path> for agent '{agent}'.")
                        })?;
                    install_agent_hooks(&path, kind)?;
                    println!("Installed Terminal United hooks into {}", path.display());
                    Ok(())
                }
                Some(HookAction::Uninstall { config }) => {
                    let kind = AgentKind::parse(&agent);
                    let path = config
                        .or_else(|| default_agent_config_path(kind))
                        .ok_or_else(|| {
                            anyhow::anyhow!("Specify --config <path> for agent '{agent}'.")
                        })?;
                    uninstall_agent_hooks(&path)?;
                    println!("Removed Terminal United hooks from {}", path.display());
                    Ok(())
                }
            }
        }
    }
}
