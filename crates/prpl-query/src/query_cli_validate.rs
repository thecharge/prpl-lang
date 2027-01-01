//! Fail-closed SQL/HQL read-only validation and `CREATE TEMP VIEW` lexical checking.

const ALLOWED_QUERY_HEADS: &[&str] = &["SELECT", "WITH", "EXPLAIN", "VALUES"];

const FORBIDDEN_SQL_KEYWORDS: &[&str] = &[
    "INSERT",
    "UPDATE",
    "DELETE",
    "DROP",
    "ALTER",
    "REPLACE",
    "ATTACH",
    "DETACH",
    "VACUUM",
    "REINDEX",
    "PRAGMA",
    "CREATE",
    "SAVEPOINT",
    "RELEASE",
    "BEGIN",
    "COMMIT",
    "ROLLBACK",
    "LOAD_EXTENSION",
];

/// Validate that `sql` is a single read-only query (`SELECT`, `WITH`, `EXPLAIN`, or `VALUES`).
pub fn validate_readonly_query(sql: &str) -> Result<String, String> {
    let trimmed = sql.trim();
    if trimmed.is_empty() {
        let msg = "SQL query is empty".to_owned();
        return Err(msg);
    }
    let stripped = strip_sql_comments_and_literals(trimmed)?;
    let body = stripped.trim_end().trim_end_matches(';').trim();
    if body.contains(';') {
        let msg = "multi-statement SQL containing ';' is forbidden".to_owned();
        return Err(msg);
    }
    let tokens = tokenize_upper_identifiers(body);
    let head = tokens.first().map_or("", String::as_str);
    if !ALLOWED_QUERY_HEADS.contains(&head) {
        let msg = format!("query must start with SELECT, WITH, EXPLAIN, or VALUES (got '{head}')");
        return Err(msg);
    }
    for token in &tokens {
        if FORBIDDEN_SQL_KEYWORDS.contains(&token.as_str()) {
            let msg = format!("read-only query forbids keyword '{token}'");
            return Err(msg);
        }
    }
    Ok(trimmed.trim_end_matches(';').trim().to_owned())
}

/// Validate that a single SQL statement is `CREATE TEMP VIEW [IF NOT EXISTS] <name> AS SELECT|WITH ...`.
pub fn validate_temp_view_ddl(stmt: &str) -> Result<(), String> {
    let trimmed = stmt.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let stripped = strip_sql_comments_and_literals(trimmed)?;
    let tokens = tokenize_upper_identifiers(&stripped);
    if tokens.len() < 6 {
        let msg = "view file statement is too short to be CREATE TEMP VIEW".to_owned();
        return Err(msg);
    }
    let is_temp = tokens[1] == "TEMP" || tokens[1] == "TEMPORARY";
    if tokens[0] != "CREATE" || !is_temp || tokens[2] != "VIEW" {
        let msg =
            "view files may only contain CREATE TEMP VIEW statements (non-temp DDL/DML forbidden)"
                .to_owned();
        return Err(msg);
    }
    let mut idx = 3;
    if tokens.get(idx..idx + 3) == Some(&["IF".into(), "NOT".into(), "EXISTS".into()]) {
        idx += 3;
    }
    if idx + 2 >= tokens.len() {
        let msg = "CREATE TEMP VIEW missing view name or AS clause".to_owned();
        return Err(msg);
    }
    let as_pos = tokens[idx..]
        .iter()
        .position(|t| t == "AS")
        .map(|off| idx + off);
    let Some(as_idx) = as_pos else {
        let msg = "CREATE TEMP VIEW missing AS SELECT|WITH body".to_owned();
        return Err(msg);
    };
    let body_head = tokens.get(as_idx + 1).map_or("", String::as_str);
    if body_head != "SELECT" && body_head != "WITH" {
        let msg =
            format!("CREATE TEMP VIEW body must start with SELECT or WITH (got '{body_head}')");
        return Err(msg);
    }
    for tok in &tokens[as_idx + 1..] {
        if FORBIDDEN_SQL_KEYWORDS.contains(&tok.as_str()) {
            let msg = format!("CREATE TEMP VIEW body forbids keyword '{tok}'");
            return Err(msg);
        }
    }
    Ok(())
}

pub(super) fn split_sql_statements(sql: &str) -> Result<Vec<String>, String> {
    let bytes = sql.as_bytes();
    let mut stmts = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\'' || bytes[i] == b'"' {
            i = skip_quoted(bytes, i, bytes[i])?;
        } else if bytes[i] == b'-' && bytes.get(i + 1) == Some(&b'-') {
            i = skip_line_comment(bytes, i);
        } else if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i = skip_block_comment(bytes, i)?;
        } else if bytes[i] == b';' {
            stmts.push(sql[start..i].to_owned());
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < sql.len() {
        stmts.push(sql[start..].to_owned());
    }
    Ok(stmts)
}

fn strip_sql_comments_and_literals(sql: &str) -> Result<String, String> {
    let bytes = sql.as_bytes();
    let mut out = String::with_capacity(sql.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\'' || bytes[i] == b'"' {
            i = skip_quoted(bytes, i, bytes[i])?;
            out.push(' ');
        } else if bytes[i] == b'-' && bytes.get(i + 1) == Some(&b'-') {
            i = skip_line_comment(bytes, i);
            out.push(' ');
        } else if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i = skip_block_comment(bytes, i)?;
            out.push(' ');
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    Ok(out)
}

fn skip_line_comment(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 2;
    while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
    }
    i
}

fn skip_quoted(bytes: &[u8], start: usize, quote: u8) -> Result<usize, String> {
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == quote {
            if bytes.get(i + 1) == Some(&quote) {
                i += 2;
                continue;
            }
            return Ok(i + 1);
        }
        i += 1;
    }
    let msg = "unterminated SQL string literal".to_owned();
    Err(msg)
}

fn skip_block_comment(bytes: &[u8], start: usize) -> Result<usize, String> {
    let mut i = start + 2;
    while i + 1 < bytes.len() {
        if bytes[i] == b'*' && bytes[i + 1] == b'/' {
            return Ok(i + 2);
        }
        i += 1;
    }
    let msg = "unterminated SQL block comment".to_owned();
    Err(msg)
}

fn tokenize_upper_identifiers(sql: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    for ch in sql.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch.to_ascii_uppercase());
        } else if !cur.is_empty() {
            tokens.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}
