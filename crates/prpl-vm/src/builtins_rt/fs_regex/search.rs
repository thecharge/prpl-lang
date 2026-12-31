//! File searches compile before opening a file, even for an empty batch.
use crate::eval::{Control, Vm};
use crate::value::{Value, show_value};
use indexmap::IndexMap;
use prpl_stdlib::Regex;
use std::ops::Range;

const FIXED: u32 = 1;
const ICASE: u32 = 1 << 1;
const INVERT: u32 = 1 << 2;
const LINE_NUM: u32 = 1 << 3;
const COUNT: u32 = 1 << 4;
const FILES: u32 = 1 << 5;
const PRINT: u32 = 1 << 6;
const WORD: u32 = 1 << 7;
const LINE: u32 = 1 << 8;
const COL: u32 = 1 << 9;
const BYTE: u32 = 1 << 10;
const ONLY: u32 = 1 << 11;
const COUNT_MATCHES: u32 = 1 << 12;
const FILE_NAME: u32 = 1 << 13;
const WITHOUT: u32 = 1 << 14;
const QUIET: u32 = 1 << 15;
const VIMGREP: u32 = 1 << 16;

const SWITCHES: [(&str, u32); 17] = [
    ("fixed", FIXED),
    ("ignore_case", ICASE),
    ("invert", INVERT),
    ("line_numbers", LINE_NUM),
    ("count_only", COUNT),
    ("files_only", FILES),
    ("print_direct", PRINT),
    ("word_regexp", WORD),
    ("line_regexp", LINE),
    ("column", COL),
    ("byte_offset", BYTE),
    ("only_matching", ONLY),
    ("count_matches", COUNT_MATCHES),
    ("show_filename", FILE_NAME),
    ("files_without", WITHOUT),
    ("quiet", QUIET),
    ("vimgrep", VIMGREP),
];

struct Search {
    patterns: Vec<Regex>,
    flags: u32,
    max: i64,
    prefix: String,
}

#[derive(Default)]
struct Found {
    matches: i64,
    spans: i64,
    bytes: i64,
    error: bool,
    lines: Vec<Value>,
}

impl Found {
    fn result(self, files: Option<i64>) -> Value {
        let mut rec = IndexMap::new();
        rec.insert("matches".to_owned(), Value::Int(self.matches));
        rec.insert("match_spans".to_owned(), Value::Int(self.spans));
        if let Some(count) = files {
            rec.insert("files_matched".to_owned(), Value::Int(count));
        }
        rec.insert("bytes".to_owned(), Value::Int(self.bytes));
        rec.insert("error".to_owned(), Value::Bool(self.error));
        if files.is_none() {
            rec.insert("lines".to_owned(), Value::List(self.lines));
        }
        Value::Record(rec)
    }
}

impl Search {
    fn compile(pattern: &str, opts: Option<&Value>, line: usize) -> Result<Self, Control> {
        let mut flags = 0;
        let mut prefix = String::new();
        let mut max = 0;
        let mut raw = Vec::new();
        if let Some(Value::Record(m)) = opts {
            for (key, bit) in SWITCHES {
                if matches!(m.get(key), Some(Value::Bool(true))) {
                    flags |= bit;
                }
            }
            if let Some(Value::Int(n)) = m.get("max_count") {
                max = *n;
            }
            if let Some(p) = m.get("prefix") {
                prefix = show_value(p);
            }
            if let Some(Value::List(list)) = m.get("patterns") {
                if list.len() > prpl_constants::REGEX_PATTERNS {
                    return Err(Vm::invalid_pattern(line));
                }
                raw.extend(list.iter().map(show_value));
            }
        }
        if raw.is_empty() {
            raw.push(pattern.to_owned());
        }
        let mut patterns = Vec::with_capacity(raw.len());
        for pat in raw {
            let ignore = flags & ICASE != 0;
            patterns.push(if flags & FIXED != 0 {
                Regex::fixed(&pat, ignore)
            } else {
                Vm::compile_regex(&pat, ignore, line)?
            });
        }
        Ok(Self {
            patterns,
            flags,
            max,
            prefix,
        })
    }

    const fn has(&self, flags: u32) -> bool {
        self.flags & flags != 0
    }

    fn match_line(&self, line: &str, spans: &mut Vec<Range<usize>>) -> bool {
        spans.clear();
        let word = self.has(WORD);
        let full = self.has(LINE);
        if !self.has(INVERT) && self.has(ONLY | COUNT_MATCHES | WORD | LINE | COL | VIMGREP) {
            spans.extend(Regex::spans_in(&self.patterns, line, word, full));
            return !spans.is_empty();
        }
        let matched = if word || full {
            Regex::spans_in(&self.patterns, line, word, full)
                .next()
                .is_some()
        } else {
            self.patterns.iter().any(|re| re.is_match(line))
        };
        matched != self.has(INVERT)
    }

    fn format(&self, num: usize, base: usize, start: usize, text: &str) -> String {
        use std::fmt::Write;
        let mut out = String::new();
        if !self.prefix.is_empty() {
            out.push_str(&self.prefix);
            out.push(':');
        }
        if self.has(LINE_NUM | VIMGREP) {
            write!(out, "{num}:").unwrap();
        }
        if self.has(COL | VIMGREP) {
            write!(out, "{}:", start + 1).unwrap();
        }
        if self.has(BYTE) {
            let offset = if self.has(ONLY) { base + start } else { base };
            write!(out, "{offset}:").unwrap();
        }
        out.push_str(text);
        out
    }

    fn selected(
        &self,
        found: &mut Found,
        num: usize,
        base: usize,
        line: &str,
        spans: &[Range<usize>],
    ) {
        found.matches += 1;
        found.spans += i64::try_from(spans.len().max(1)).unwrap_or(i64::MAX);
        if self.has(COUNT | COUNT_MATCHES | FILES | WITHOUT | QUIET) {
            return;
        }
        if self.has(ONLY | VIMGREP) && !spans.is_empty() {
            for span in spans {
                let text = if self.has(ONLY) {
                    &line[span.clone()]
                } else {
                    line
                };
                found
                    .lines
                    .push(Value::Text(self.format(num, base, span.start, text)));
            }
        } else {
            let col = spans.first().map_or(0, |s| s.start);
            found
                .lines
                .push(Value::Text(self.format(num, base, col, line)));
        }
    }

    fn scan(&self, input: &str) -> Found {
        let mut found = Found {
            bytes: i64::try_from(input.len()).unwrap_or(i64::MAX),
            ..Found::default()
        };
        let mut spans = Vec::new();
        let mut offset = 0;
        for (i, raw) in input.split_inclusive('\n').enumerate() {
            let line = raw.strip_suffix('\n').unwrap_or(raw);
            let line = line.strip_suffix('\r').unwrap_or(line);
            if self.match_line(line, &mut spans) {
                self.selected(&mut found, i + 1, offset, line, &spans);
                if self.has(FILES | QUIET) || (self.max > 0 && found.matches >= self.max) {
                    break;
                }
            }
            offset += raw.len();
        }
        found
    }

    fn summary(&self, path: &str, found: &Found) -> Option<String> {
        if self.has(QUIET) {
            return None;
        }
        if (self.has(FILES) && found.matches > 0)
            || (self.has(WITHOUT) && found.matches == 0 && !found.error)
        {
            return Some(path.to_owned());
        }
        if self.has(COUNT | COUNT_MATCHES) && found.matches > 0 {
            let n = if self.has(COUNT_MATCHES) {
                found.spans
            } else {
                found.matches
            };
            return Some(if self.has(FILE_NAME) {
                format!("{path}:{n}")
            } else {
                n.to_string()
            });
        }
        None
    }
}

impl Vm<'_> {
    fn scan_file(&self, search: &Search, path: &str) -> Found {
        let key = path.strip_prefix("./").unwrap_or(path);
        if let Some(input) = self
            .virtual_fs
            .get(path)
            .or_else(|| self.virtual_fs.get(key))
            .or_else(|| self.cfg.virtual_files.get(path))
        {
            return search.scan(input);
        }
        if self.cfg.uses_virtual_files() || self.cfg.sandbox_fs {
            return Found {
                error: true,
                ..Found::default()
            };
        }
        match std::fs::read_to_string(self.resolve_fs_path(path)) {
            Ok(input) => search.scan(&input),
            Err(_) => Found {
                error: true,
                ..Found::default()
            },
        }
    }

    fn write_matches(&mut self, found: &mut Found, line: usize) -> Result<(), Control> {
        for entry in found.lines.drain(..) {
            if let Value::Text(text) | Value::JsonText(text) = entry {
                self.write_line(&text, line)?;
            }
        }
        Ok(())
    }

    pub(super) fn search_paths(
        &mut self,
        pattern: &str,
        batch: bool,
        args: &[Value],
        line: usize,
    ) -> Result<Value, Control> {
        let mut search = Search::compile(pattern, args.get(2), line)?;
        if !batch {
            let path = show_value(args.get(1).unwrap_or(&Value::Void));
            let mut found = self.scan_file(&search, &path);
            if search.has(PRINT) {
                self.write_matches(&mut found, line)?;
            }
            return Ok(found.result(None));
        }
        let mut total = Found::default();
        let mut files = 0;
        if let Some(Value::List(paths)) = args.get(1) {
            for value in paths {
                let path = show_value(value);
                search.prefix = if search.has(FILE_NAME) {
                    path.clone()
                } else {
                    String::new()
                };
                let mut found = self.scan_file(&search, &path);
                total.matches += found.matches;
                total.spans += found.spans;
                total.bytes += found.bytes;
                total.error |= found.error;
                files += i64::from(found.matches > 0);
                if let Some(summary) = search.summary(&path, &found) {
                    self.write_line(&summary, line)?;
                } else {
                    self.write_matches(&mut found, line)?;
                }
                if search.has(QUIET) && found.matches > 0 {
                    break;
                }
            }
        }
        Ok(total.result(Some(files)))
    }
}
