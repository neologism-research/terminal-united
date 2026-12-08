//! Input validation, text sanitization, and spatial helpers.

use thiserror::Error;

use crate::{MAX_BBS_BODY_CHARS, MAX_BBS_TITLE_CHARS, MAX_CHAT_CHARS, PROXIMITY_CHAT_RADIUS, Pos};

const RESERVED_HANDLES: &[&str] = &["admin", "system", "dealer", "server", "mod", "root", "you"];

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ValidationError {
    #[error("handle must be 3-20 characters long")]
    HandleLength,
    #[error("handle must start with a letter or digit and use only a-z, 0-9, _, -")]
    HandleFormat,
    #[error("handle '{0}' is reserved")]
    HandleReserved(String),
    #[error("text cannot be empty")]
    EmptyText,
    #[error("text exceeds maximum length of {0} characters")]
    TextTooLong(usize),
}

/// Normalize and validate a user handle (`3..=20` chars, `[a-z0-9_-]`, starts with alnum).
pub fn validate_handle(raw: &str) -> Result<String, ValidationError> {
    let normalized = raw.trim().to_ascii_lowercase();
    let len = normalized.len();
    if !(3..=20).contains(&len) {
        return Err(ValidationError::HandleLength);
    }

    let mut chars = normalized.chars();
    let Some(first) = chars.next() else {
        return Err(ValidationError::HandleLength);
    };
    if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
        return Err(ValidationError::HandleFormat);
    }
    if !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-') {
        return Err(ValidationError::HandleFormat);
    }

    if RESERVED_HANDLES.contains(&normalized.as_str()) {
        return Err(ValidationError::HandleReserved(normalized));
    }

    Ok(normalized)
}

/// Strip ANSI escape sequences and control characters from untrusted display text.
///
/// Preserves newlines only when `allow_newlines` is `true` (e.g. BBS body).
pub fn sanitize_text(raw: &str, allow_newlines: bool) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();

    while let Some(c) = chars.next() {
        if c == '\x1b' {
            // Skip CSI (`ESC [ ... final`) or OSC (`ESC ] ... BEL/ST`) sequences.
            match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(next) = chars.next() {
                        if next == '\x07' {
                            break;
                        }
                        if next == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            }
            continue;
        }

        if c == '\n' && allow_newlines {
            out.push('\n');
            continue;
        }
        if c.is_control() {
            continue;
        }
        out.push(c);
    }

    out.trim().to_owned()
}

/// Sanitize and validate a chat message (max `MAX_CHAT_CHARS`, single-line).
pub fn sanitize_chat_text(raw: &str) -> Result<String, ValidationError> {
    let cleaned = sanitize_text(raw, false);
    if cleaned.is_empty() {
        return Err(ValidationError::EmptyText);
    }
    if cleaned.chars().count() > MAX_CHAT_CHARS {
        return Err(ValidationError::TextTooLong(MAX_CHAT_CHARS));
    }
    Ok(cleaned)
}

/// Sanitize and validate a BBS title and body.
pub fn sanitize_bbs_post(title: &str, body: &str) -> Result<(String, String), ValidationError> {
    let clean_title = sanitize_text(title, false);
    if clean_title.is_empty() {
        return Err(ValidationError::EmptyText);
    }
    if clean_title.chars().count() > MAX_BBS_TITLE_CHARS {
        return Err(ValidationError::TextTooLong(MAX_BBS_TITLE_CHARS));
    }

    let clean_body = sanitize_text(body, true);
    if clean_body.is_empty() {
        return Err(ValidationError::EmptyText);
    }
    if clean_body.chars().count() > MAX_BBS_BODY_CHARS {
        return Err(ValidationError::TextTooLong(MAX_BBS_BODY_CHARS));
    }

    Ok((clean_title, clean_body))
}

/// Chebyshev distance between two tiles (`max(|dx|, |dy|)`).
pub const fn chebyshev_distance(a: Pos, b: Pos) -> i32 {
    let dx = (a.x - b.x).abs();
    let dy = (a.y - b.y).abs();
    if dx > dy { dx } else { dy }
}

/// Whether two tile positions are within Phase 1 proximity chat radius (`<= 6`).
pub const fn in_proximity_range(a: Pos, b: Pos) -> bool {
    chebyshev_distance(a, b) <= PROXIMITY_CHAT_RADIUS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_handle_accepts_clean_handles_and_lowercases() {
        assert_eq!(validate_handle("  Kenny_01 ").unwrap(), "kenny_01");
        assert_eq!(validate_handle("a-b").unwrap(), "a-b");
    }

    #[test]
    fn validate_handle_rejects_short_long_reserved_and_symbols() {
        assert_eq!(validate_handle("ab"), Err(ValidationError::HandleLength));
        assert_eq!(
            validate_handle("a".repeat(21).as_str()),
            Err(ValidationError::HandleLength)
        );
        assert_eq!(
            validate_handle("_kenny"),
            Err(ValidationError::HandleFormat)
        );
        assert_eq!(
            validate_handle("kenny!"),
            Err(ValidationError::HandleFormat)
        );
        assert_eq!(
            validate_handle("Admin"),
            Err(ValidationError::HandleReserved("admin".to_owned()))
        );
    }

    #[test]
    fn sanitize_chat_strips_ansi_csi_osc_and_control_chars() {
        let dirty = "\x1b[31mhi\x1b[0m \x1b]7501;state=blocked\x07\r\nthere\x00!";
        assert_eq!(sanitize_chat_text(dirty).unwrap(), "hi there!");
    }

    #[test]
    fn sanitize_chat_rejects_empty_and_overlong() {
        assert_eq!(
            sanitize_chat_text("   \x1b[0m "),
            Err(ValidationError::EmptyText)
        );
        let over = "x".repeat(MAX_CHAT_CHARS + 1);
        assert_eq!(
            sanitize_chat_text(&over),
            Err(ValidationError::TextTooLong(MAX_CHAT_CHARS))
        );
    }

    #[test]
    fn proximity_uses_chebyshev_radius_six() {
        let origin = Pos::new(10, 10);
        assert!(in_proximity_range(origin, Pos::new(16, 16)));
        assert!(!in_proximity_range(origin, Pos::new(17, 10)));
        assert!(!in_proximity_range(origin, Pos::new(10, 3)));
    }
}
