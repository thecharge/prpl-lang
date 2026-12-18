//! Match executable documentation against its reviewed curriculum.

use prpl_config::lessons::LessonManifest;
use prpl_diag::{Diagnostic, documentation};
use std::{collections::BTreeSet, fs, io, path::Path};

pub(super) fn check(
    file: &str,
    targets: &BTreeSet<String>,
) -> Result<Option<LessonManifest>, Vec<Diagnostic>> {
    let path = LessonManifest::path(Path::new(file));
    let manifest_file = path.to_string_lossy();
    let invalid = |detail: String| vec![documentation::invalid_curriculum(&manifest_file, &detail)];
    let source = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(invalid(e.to_string())),
    };
    let manifest = LessonManifest::parse(&source).map_err(|e| invalid(e.to_string()))?;
    let mut diagnostics: Vec<_> = manifest
        .lessons
        .difference(targets)
        .map(|slug| documentation::missing_lesson(file, slug))
        .collect();
    diagnostics.extend(
        targets
            .difference(&manifest.lessons)
            .map(|slug| documentation::missing_lesson(&manifest_file, slug)),
    );
    if diagnostics.is_empty() {
        Ok(Some(manifest))
    } else {
        Err(diagnostics)
    }
}

#[test]
fn unreadable_curriculum_is_distinct_from_an_absent_one() {
    let ws = prpl_test_support::TempWorkspace::new("curriculum");
    let path = ws.path().join("main.prpl");
    let file = path.to_str().unwrap();
    assert!(check(file, &BTreeSet::new()).unwrap().is_none());
    fs::create_dir(LessonManifest::path(&path)).unwrap();
    assert!(check(file, &BTreeSet::new()).is_err());
}
