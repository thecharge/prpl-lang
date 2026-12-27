//! Combine independently lowered PRPL tests only when their generated C prefixes match.
//! Each invocation runs one original entry point in a new process.
use std::collections::BTreeMap;

const VOID: &str = "void) {\n";
const ARGS: &str = "int _c_argc, char **_c_argv) {\n";

fn parts(source: &str) -> Option<(&str, &str)> {
    let (prefix, entry) = source.rsplit_once("\nint main(")?;
    if entry.starts_with(VOID) || entry.starts_with(ARGS) {
        Some((prefix, entry))
    } else {
        None
    }
}

/// One translation unit and the case indices accepted by its entry point.
pub struct Group {
    /// Complete generated source, verbatim for a single case.
    pub source: String,
    /// Original case indices. Pass an index only for multi-case groups.
    pub cases: Vec<usize>,
}

fn combine(prefix: &str, entries: Vec<(usize, &str)>) -> Group {
    let cases = entries.iter().map(|(index, _)| *index).collect();
    if let [(_, entry)] = entries.as_slice() {
        return Group {
            source: format!("{prefix}\nint main({entry}"),
            cases,
        };
    }
    let mut symbol = String::from("prpl_suite_");
    while prefix.contains(&symbol) || entries.iter().any(|(_, entry)| entry.contains(&symbol)) {
        symbol.push('_');
    }
    let mut source = format!("{prefix}\n#include <string.h>\n");
    let mut select = String::from(
        "int main(int argc, char **argv) {\n    if (argc != 2) return 125;\n    const char *selected = argv[1];\n    argv[1] = NULL;\n",
    );
    for (index, entry) in entries {
        let idx = index.to_string();
        let args = if entry.starts_with(VOID) {
            ""
        } else {
            "1, argv"
        };
        for part in ["static int ", &symbol, &idx, "(", entry, "\n"] {
            source.push_str(part);
        }
        for part in [
            "    if (strcmp(selected, \"",
            &idx,
            "\") == 0) return ",
            &symbol,
            &idx,
            "(",
            args,
            ");\n",
        ] {
            select.push_str(part);
        }
    }
    source.push_str(&select);
    source.push_str("    return 125;\n}\n");
    Group { source, cases }
}

/// Partition one suite and one memory policy. Never merge different runtime definitions.
#[must_use]
pub fn groups(sources: &[String]) -> Vec<Group> {
    let mut matching = BTreeMap::<&str, Vec<_>>::new();
    let mut result = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        if let Some((prefix, entry)) = parts(source) {
            matching.entry(prefix).or_default().push((index, entry));
        } else {
            result.push(Group {
                source: source.clone(),
                cases: vec![index],
            });
        }
    }
    result.extend(
        matching
            .into_iter()
            .map(|(prefix, entries)| combine(prefix, entries)),
    );
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    // A name collision must yield a compilable dispatch table, never an infinite search.
    fn partition(sources: Vec<String>) -> Vec<Group> {
        let (sender, receiver) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            sender.send(groups(&sources)).expect("return groups");
        });
        let result = receiver
            .recv_timeout(Duration::from_secs(1))
            .expect("small suite must terminate");
        worker.join().unwrap();
        result
    }

    #[test]
    fn only_compatible_entries_share_dispatch_and_keep_original_indices() {
        let sources = [
            "/* no entry */\n",
            "/* shared */\nint main(void) {\nreturn 41;\n}\n",
            "/* shared */\nint main(int argc, char **argv) {\nreturn argc;\n}\n",
            "/* other */\nint main(void) {\nreturn 13;\n}\n",
            "/* shared */\nint main(int _c_argc, char **_c_argv) {\nreturn _c_argc;\n}\n",
        ]
        .map(str::to_owned);
        let all = partition(sources.to_vec());
        assert_eq!(all.len(), 4);
        for index in [0, 2, 3] {
            let single = all.iter().find(|g| g.cases == [index]).unwrap();
            assert_eq!(single.source, sources[index]);
        }
        let bundle = &all.iter().find(|g| g.cases == [1, 4]).unwrap().source;
        assert_eq!(bundle.matches("/* shared */").count(), 1);
        assert!(bundle.contains("static int prpl_suite_1(void) {\nreturn 41;\n}"));
        assert!(bundle.contains(
            "static int prpl_suite_4(int _c_argc, char **_c_argv) {\nreturn _c_argc;\n}"
        ));
        assert!(bundle.contains("if (argc != 2) return 125;"));
        assert!(bundle.contains("const char *selected = argv[1];\n    argv[1] = NULL;"));
        assert!(bundle.contains("if (strcmp(selected, \"1\") == 0) return prpl_suite_1();"));
        assert!(bundle.contains("if (strcmp(selected, \"4\") == 0) return prpl_suite_4(1, argv);"));
        assert!(bundle.ends_with("    return 125;\n}\n"));
    }

    #[test]
    fn avoid_external_names_in_both_preamble_and_individual_cases() {
        for (prefix, call) in [
            ("extern int prpl_suite_0(void);", "return 0;"),
            (
                "/* shared */",
                "extern int prpl_suite_0(void); return prpl_suite_0();",
            ),
        ] {
            let all = partition(vec![
                format!("{prefix}\nint main(void) {{\n{call}\n}}\n"),
                format!("{prefix}\nint main(void) {{\nreturn 1;\n}}\n"),
            ]);
            assert_eq!(all.len(), 1);
            let unit = &all[0];
            assert_eq!(unit.cases, [0, 1]);
            assert!(unit.source.contains(prefix) && unit.source.contains(call));
            for i in [0, 1] {
                assert!(
                    unit.source
                        .contains(&format!("static int prpl_suite__{i}(void)"))
                );
                assert!(unit.source.contains(&format!("return prpl_suite__{i}();")));
            }
        }
    }
}
