//! W3C DTCG 2025.10 design token resolver and ANSI terminal styling (`std/ui`, `Task 18.12`).

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// A single resolved W3C DTCG 2025.10 design token.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedToken {
    /// Dot-separated token path (e.g. `color.brand.primary`).
    pub path: String,
    /// Effective `$type` (explicit or inherited from an ancestor group).
    pub token_type: Option<String>,
    /// Optional `$description` metadata.
    pub description: Option<String>,
    /// Fully resolved JSON value (with `{alias.path}` references expanded).
    pub value: Value,
}

/// W3C DTCG 2025.10 token store with group `$type` inheritance and alias resolution.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DesignTokens {
    tokens: BTreeMap<String, ResolvedToken>,
}

struct RawToken {
    token_type: Option<String>,
    description: Option<String>,
    value: Value,
}

fn collect_raw(
    node: &Value,
    prefix: &str,
    inherited_type: Option<&str>,
    out: &mut BTreeMap<String, RawToken>,
) -> Result<(), String> {
    let Some(obj) = node.as_object() else {
        return Err(prpl_diag::stdlib::ui_expected_object(prefix));
    };
    let group_type = obj.get("$type").and_then(Value::as_str).or(inherited_type);
    if let Some(val) = obj.get("$value") {
        if prefix.is_empty() {
            return Err(prpl_diag::stdlib::UI_ROOT_BARE_TOKEN.to_owned());
        }
        let description = obj
            .get("$description")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        out.insert(
            prefix.to_owned(),
            RawToken {
                token_type: group_type.map(ToOwned::to_owned),
                description,
                value: val.clone(),
            },
        );
        return Ok(());
    }
    for (k, v) in obj {
        if k.starts_with('$') {
            continue;
        }
        let child = if prefix.is_empty() {
            k.clone()
        } else {
            format!("{prefix}.{k}")
        };
        if v.is_object() {
            collect_raw(v, &child, group_type, out)?;
        }
    }
    Ok(())
}

fn alias_target(val: &Value) -> Option<&str> {
    let s = val.as_str()?;
    let inner = s.strip_prefix('{')?.strip_suffix('}')?;
    if inner.is_empty() || inner.contains('{') || inner.contains('}') {
        return None;
    }
    Some(inner)
}

fn resolve_value(
    val: &Value,
    raw: &BTreeMap<String, RawToken>,
    visiting: &mut BTreeSet<String>,
) -> Result<Value, String> {
    if let Some(target) = alias_target(val) {
        if !visiting.insert(target.to_owned()) {
            return Err(prpl_diag::stdlib::ui_cyclic_alias(target));
        }
        let target_tok = raw
            .get(target)
            .ok_or_else(|| prpl_diag::stdlib::ui_unresolved_alias(target))?;
        let resolved = resolve_value(&target_tok.value, raw, visiting)?;
        visiting.remove(target);
        return Ok(resolved);
    }
    match val {
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(resolve_value(item, raw, visiting)?);
            }
            Ok(Value::Array(out))
        }
        Value::Object(map) => {
            let mut out = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                out.insert(k.clone(), resolve_value(v, raw, visiting)?);
            }
            Ok(Value::Object(out))
        }
        _ => Ok(val.clone()),
    }
}

impl DesignTokens {
    /// Parse and resolve a W3C DTCG 2025.10 JSON document.
    pub fn from_json(raw_json: &str) -> Result<Self, String> {
        let root: Value =
            serde_json::from_str(raw_json).map_err(|e| prpl_diag::stdlib::ui_invalid_json(&e))?;
        let mut raw = BTreeMap::new();
        collect_raw(&root, "", None, &mut raw)?;
        let mut tokens = BTreeMap::new();
        for (path, entry) in &raw {
            let mut visiting = BTreeSet::new();
            visiting.insert(path.clone());
            let resolved = resolve_value(&entry.value, &raw, &mut visiting)?;
            tokens.insert(
                path.clone(),
                ResolvedToken {
                    path: path.clone(),
                    token_type: entry.token_type.clone(),
                    description: entry.description.clone(),
                    value: resolved,
                },
            );
        }
        Ok(Self { tokens })
    }

    /// Look up a resolved token by its dot-separated path.
    pub fn get(&self, path: &str) -> Option<&ResolvedToken> {
        self.tokens.get(path)
    }

    /// Look up a resolved token and format its value as a display string.
    pub fn resolve_str(&self, path: &str) -> Option<String> {
        let tok = self.tokens.get(path)?;
        Some(match &tok.value {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        })
    }

    /// Return all resolved token paths in sorted order.
    pub fn keys(&self) -> Vec<String> {
        self.tokens.keys().cloned().collect()
    }

    /// Render all resolved scalar tokens as CSS custom properties (`--path: value;`).
    pub fn to_css_vars(&self) -> String {
        let mut out = String::new();
        for (path, tok) in &self.tokens {
            let css_name = path.replace('.', "-");
            let val = match &tok.value {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            let _ = writeln!(out, "--{css_name}: {val};");
        }
        out
    }
}

fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let h = hex.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some((r, g, b))
}

const ANSI_STYLE_TABLE: &[(&str, &str)] = &[
    ("bold", "1"),
    ("dim", "2"),
    ("italic", "3"),
    ("underline", "4"),
    ("blink", "5"),
    ("reverse", "7"),
    ("strikethrough", "9"),
    ("black", "30"),
    ("red", "31"),
    ("green", "32"),
    ("yellow", "33"),
    ("blue", "34"),
    ("magenta", "35"),
    ("cyan", "36"),
    ("white", "37"),
    ("bright_black", "90"),
    ("bright_red", "91"),
    ("bright_green", "92"),
    ("bright_yellow", "93"),
    ("bright_blue", "94"),
    ("bright_magenta", "95"),
    ("bright_cyan", "96"),
    ("bright_white", "97"),
    ("bg_black", "40"),
    ("bg_red", "41"),
    ("bg_green", "42"),
    ("bg_yellow", "43"),
    ("bg_blue", "44"),
    ("bg_magenta", "45"),
    ("bg_cyan", "46"),
    ("bg_white", "47"),
];

fn style_code(token: &str) -> Option<String> {
    if let Some(bg_hex) = token.strip_prefix("bg:#") {
        let (r, g, b) = parse_hex_rgb(&format!("#{bg_hex}"))?;
        return Some(format!("48;2;{r};{g};{b}"));
    }
    if token.starts_with('#') {
        let (r, g, b) = parse_hex_rgb(token)?;
        return Some(format!("38;2;{r};{g};{b}"));
    }
    ANSI_STYLE_TABLE
        .iter()
        .find(|(name, _)| *name == token)
        .map(|(_, code)| (*code).to_owned())
}

/// Wrap `text` in ANSI SGR escape sequences for comma- or space-separated `style` tokens.
pub fn ansi_style(text: &str, style: &str) -> String {
    let mut codes = Vec::new();
    for part in style.split(|c: char| c == ',' || c.is_ascii_whitespace()) {
        let tok = part.trim().to_ascii_lowercase();
        if tok.is_empty() {
            continue;
        }
        if let Some(code) = style_code(&tok) {
            codes.push(code);
        }
    }
    if codes.is_empty() {
        return text.to_owned();
    }
    format!("\x1b[{}m{text}\x1b[0m", codes.join(";"))
}

/// Strip ANSI CSI (`\x1b[...`) and OSC (`\x1b]...`) escape sequences from `text`.
pub fn strip_ansi(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1b && i + 1 < bytes.len() {
            if bytes[i + 1] == b'[' {
                i += 2;
                while i < bytes.len() && !(0x40..=0x7e).contains(&bytes[i]) {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
                continue;
            }
            if bytes[i + 1] == b']' {
                i += 2;
                while i < bytes.len() {
                    if bytes[i] == 0x07 {
                        i += 1;
                        break;
                    }
                    if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                        i += 2;
                        break;
                    }
                    i += 1;
                }
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dtcg_inheritance_and_alias_resolution() {
        let doc = r##"{
            "color": {
                "$type": "color",
                "base": { "$value": "#6c3ce9", "$description": "Brand purple" },
                "accent": { "$value": "{color.base}" }
            },
            "spacing": {
                "$type": "dimension",
                "md": { "$value": "16px" }
            }
        }"##;
        let tokens = DesignTokens::from_json(doc).unwrap();
        assert_eq!(
            tokens.resolve_str("color.accent").as_deref(),
            Some("#6c3ce9")
        );
        assert_eq!(
            tokens.get("color.accent").unwrap().token_type.as_deref(),
            Some("color")
        );
        assert!(tokens.to_css_vars().contains("--spacing-md: 16px;"));
    }

    #[test]
    fn dtcg_cycle_detection() {
        let cyclic = r#"{ "a": { "$value": "{b}" }, "b": { "$value": "{a}" } }"#;
        assert!(DesignTokens::from_json(cyclic).is_err());
    }

    #[test]
    fn ansi_styling_and_stripping() {
        let styled = ansi_style("PRPL", "bold, #6c3ce9, bg_black");
        assert_eq!(styled, "\x1b[1;38;2;108;60;233;40mPRPL\x1b[0m");
        assert_eq!(strip_ansi(&styled), "PRPL");
        assert_eq!(
            strip_ansi("\x1b]0;title\x07hello\x1b[31m!\x1b[0m"),
            "hello!"
        );
    }
}
