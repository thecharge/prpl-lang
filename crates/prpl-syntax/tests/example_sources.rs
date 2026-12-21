//! Check the full example tree independently of package dependencies and language levels.
use std::path::Path;

fn parse_directory(root: &Path) -> usize {
    let mut count = 0;
    for entry in std::fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let path = entry.path();
        if kind.is_dir() {
            count += parse_directory(&path);
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "prpl") {
            let source = std::fs::read_to_string(&path).unwrap();
            let parsed = prpl_syntax::parse(&source, path.to_str().unwrap());
            assert!(
                parsed.diags.is_empty(),
                "{}: {:?}",
                path.display(),
                parsed.diags
            );
            count += 1;
        }
    }
    count
}

#[test]
fn every_example_uses_current_syntax() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let count = parse_directory(&root);
    assert!(count > 0);
    println!("Parsed {count} PRPL example files");
}

#[test]
fn published_prpl_snippets_use_current_delimiters() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut pages = vec![
        root.join("README.md"),
        root.join("docs/PRPL-Syntax.md"),
        root.join("examples/README.md"),
    ];
    for folder in ["docs/language", "docs/guides", "docs/internals"] {
        for entry in std::fs::read_dir(root.join(folder)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|ext| ext == "md") {
                pages.push(path);
            }
        }
    }
    let mut total = 0;
    for page in pages {
        let source = std::fs::read_to_string(&page).unwrap();
        for block in source.split("```prpl\n").skip(1) {
            let (snippet, _) = block.split_once("\n```").expect("closing fence");
            let (_, diagnostics) = prpl_syntax::lexer::lex(snippet, page.to_str().unwrap());
            assert!(
                diagnostics.is_empty(),
                "{}: {:?}",
                page.display(),
                diagnostics
            );
            total += 1;
        }
    }
    assert!(total > 0);
    println!("Checked {total} PRPL documentation snippets");
}
