//! LSP completion and hover support for external MCU board TOML definitions.

use prpl_config::board::BoardDefinition;
use serde_json::{Value, json};
use std::path::PathBuf;

/// Convert a `file://` LSP URI to a local filesystem path.
pub(crate) fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let raw = uri.strip_prefix("file://")?;
    let decoded = percent_encoding::percent_decode_str(raw)
        .decode_utf8()
        .ok()?;
    Some(PathBuf::from(decoded.as_ref()))
}

/// Discover the active board definition for an LSP document URI.
pub(crate) fn active_board_for_uri(uri: &str) -> Option<BoardDefinition> {
    let path = uri_to_path(uri)?;
    BoardDefinition::discover_for_file(&path).map(|(_, def)| def)
}

/// Build intuitive `board.*` completion items from the active board TOML.
pub(crate) fn board_dot_completions(uri: &str) -> Option<Vec<Value>> {
    let def = active_board_for_uri(uri)?;
    let mut items = Vec::new();
    for (name, pin) in &def.pins {
        let detail = format!("GPIO{} ({}) — {}", pin.pin, pin.mode, def.board.name);
        let doc = pin.description.as_deref().unwrap_or("Board GPIO pin");
        items.push(json!({
            "label": name,
            "kind": 5,
            "detail": detail,
            "documentation": doc
        }));
    }
    for (name, port) in &def.ports {
        let detail = format!("{} — {}", port.summary(), def.board.name);
        let doc = port
            .description
            .as_deref()
            .unwrap_or("Board peripheral port");
        items.push(json!({
            "label": name,
            "kind": 5,
            "detail": detail,
            "documentation": doc
        }));
    }
    Some(items)
}

/// Build a hover card for `board.<member>` if `uri` belongs to a project with a board TOML.
pub(crate) fn board_hover_for_word(uri: &str, word: &str) -> Option<Value> {
    let def = active_board_for_uri(uri)?;
    let md = def.hover_markdown(word)?;
    Some(json!({
        "contents": {
            "kind": "markdown",
            "value": md
        }
    }))
}
