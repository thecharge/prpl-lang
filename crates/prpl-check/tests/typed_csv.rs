//! Type preservation from a checked external row through pattern bindings.
use prpl_check::check_program_with_soundness;
use prpl_diag::{Diagnostic, Severity};
use prpl_syntax::parse;

const SOURCE: &str = include_str!("../../../examples/typed_files/csv_rows/main.prpl");

#[test]
fn field_diagnostics_preserve_distinct_accesses_on_one_line() {
    let line = "print(\"😀\", row.a, row.b, row.a)";
    let input = format!("{SOURCE}\n{line}");
    let diags = errors(&input);
    let offsets: Vec<_> = line
        .match_indices("row.")
        .map(|(i, _)| SOURCE.len() + 1 + i + 4)
        .collect();
    assert_eq!(diags.len(), offsets.len());
    for (diagnostic, offset) in diags.iter().zip(offsets) {
        assert_eq!(
            diagnostic.span,
            Some(prpl_diag::Span {
                start: offset,
                end: offset + 1
            })
        );
    }
    let fields: Vec<_> = diags.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(
        fields,
        [
            "record Reading has no field a",
            "record Reading has no field b",
            "record Reading has no field a"
        ]
    );
    assert!(
        diags
            .iter()
            .all(|d| d.code == "E005" && d.line == SOURCE.lines().count() + 2)
    );
}

#[test]
fn declared_record_fields_take_precedence_over_builtin_properties() {
    let src = "type Named = { len: text }\nlet row: Named = { len: \"one\" }\n";
    assert!(
        errors(&format!(
            "{src}let value: text = row.len\nlet names: text[] = row.keys"
        ))
        .is_empty()
    );
    assert!(
        errors(&format!("{src}let value: int = row.len"))
            .iter()
            .any(|d| d.code == "E005")
    );
}

fn assert_name_span(source: &str, diagnostic: &Diagnostic, name: &str) {
    let span = diagnostic.span.expect("token diagnostic must have a span");
    assert_eq!(&source[span.start..span.end], name);
    assert_eq!(
        source[..span.start].bytes().filter(|b| *b == b'\n').count() + 1,
        diagnostic.line
    );
}

fn errors(source: &str) -> Vec<Diagnostic> {
    let parsed = parse(source, "main.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let mut diags = check_program_with_soundness(&parsed.program, "main.prpl").diags;
    diags.retain(|d| d.severity == Severity::Error);
    diags
}

#[test]
fn indexed_reading_preserves_its_fields() {
    assert!(errors(&format!("{SOURCE}\nlet place: text = rows[0].station")).is_empty());
    let invalid = format!("{SOURCE}\nprint(rows[0].unknown)");
    let parsed = parse(&invalid, "main.prpl");
    let receiver = prpl_check::field_receiver_type(&parsed.program, "main.prpl", "unknown");
    let Some(prpl_check::SoundTy::Record { fields, .. }) = receiver else {
        panic!("Indexed row lost its record type: {receiver:?}");
    };
    assert_eq!(fields.get("station"), Some(&prpl_check::SoundTy::Text));
    assert_eq!(fields.get("online"), Some(&prpl_check::SoundTy::Bool));
    let diagnostics = errors(&invalid);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code, "E005");
    assert_name_span(&invalid, &diagnostics[0], "unknown");
}

#[test]
fn checks_each_destructured_scalar() {
    assert!(errors(SOURCE).is_empty());
    for (line, binding, expected, actual) in [
        (11, "name", "int", "text"),
        (12, "total", "text", "int"),
        (13, "active", "int", "bool"),
    ] {
        let changed = SOURCE.replace(
            &format!("{binding}: {actual}"),
            &format!("{binding}: {expected}"),
        );
        let diags = errors(&changed);
        assert_eq!(diags.len(), 1, "{diags:?}");
        let diag = &diags[0];
        let reference = changed
            .lines()
            .nth(line - 1)
            .unwrap()
            .rsplit(" = ")
            .next()
            .unwrap();
        assert_name_span(&changed, diag, reference);
        assert_eq!((diag.code.as_str(), diag.line), ("E005", line));
        assert_eq!(
            diag.message,
            format!("type mismatch in `let` binding: expected `{expected}`, got `{actual}`")
        );
    }
}

#[test]
fn renamed_field_binds_only_its_local_name() {
    let stale = SOURCE.replace("{ station,", "{ station: label,");
    let diags = errors(&stale);
    assert_eq!(diags.len(), 1, "{diags:?}");
    let diag = &diags[0];
    assert_name_span(&stale, diag, "station");
    assert_eq!(
        (diag.code.as_str(), diag.line, diag.message.as_str()),
        ("E002", 11, "unknown name 'station'")
    );
    let valid = stale.replace("= station\n", "= label\n");
    assert!(errors(&valid).is_empty());
    assert!(
        errors(&valid.replace("name: text", "name: int"))
            .iter()
            .any(|d| d.code == "E005")
    );
}

#[test]
fn interpolated_names_keep_the_original_unicode_offsets_and_lines() {
    let source = "let row = 1\nprint(\"\"\"first\n😀 {missing}\"\"\")";
    let diagnostics = errors(source);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].line, 3);
    assert_name_span(source, &diagnostics[0], "missing");
}
