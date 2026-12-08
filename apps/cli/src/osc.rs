//! OSC 7501 Program Status Protocol emitter (ADR-004).
//!
//! Terminals that understand OSC 7501 (such as Rex) surface this in tab chrome;
//! terminals that do not silently ignore the sequence.

use std::io::Write;

use shared::{Activity, RoomId};

/// Format an OSC 7501 status escape sequence terminated by BEL (`\x07`).
pub fn format_osc_7501(activity: Activity, room: RoomId, players: usize) -> String {
    format!(
        "\x1b]7501;state={};app=terminal-united;room={};players={}\x07",
        activity.osc_7501_state(),
        room.as_str(),
        players
    )
}

/// Write an OSC 7501 status sequence to any writer (typically stdout).
pub fn emit_osc_7501(
    writer: &mut impl Write,
    activity: Activity,
    room: RoomId,
    players: usize,
) -> std::io::Result<()> {
    let seq = format_osc_7501(activity, room, players);
    writer.write_all(seq.as_bytes())?;
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_valid_osc_7501_sequence() {
        let seq = format_osc_7501(Activity::Blocked, RoomId::Plaza, 4);
        assert_eq!(
            seq,
            "\x1b]7501;state=blocked;app=terminal-united;room=plaza;players=4\x07"
        );
    }

    #[test]
    fn maps_done_and_error_to_protocol_finished_and_failed() {
        assert!(format_osc_7501(Activity::Done, RoomId::Casino, 2).contains("state=finished"));
        assert!(format_osc_7501(Activity::Error, RoomId::Arcade, 1).contains("state=failed"));
    }
}
