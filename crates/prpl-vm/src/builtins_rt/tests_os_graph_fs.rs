//! Unit tests for `os_calls.rs`, `graph_calls.rs`, `fs_regex.rs`, `fs_regex/entries.rs`, and `fs_regex/ops.rs`.

use super::graph_calls::eval_std_graph_call;
use crate::eval::{Vm, VmConfig};
use crate::value::Value;
use indexmap::IndexMap;
use std::path::{Path, PathBuf};

fn txt(s: &str) -> Value {
    Value::Text(s.to_owned())
}

fn rec_field<'a>(v: &'a Value, k: &str) -> &'a Value {
    match v {
        Value::Record(m) => m.get(k).unwrap_or_else(|| panic!("missing field {k}")),
        other => panic!("expected Record, got {other:?}"),
    }
}

fn as_text(v: &Value) -> &str {
    match v {
        Value::Text(s) => s.as_str(),
        other => panic!("expected Text, got {other:?}"),
    }
}

fn as_int(v: &Value) -> i64 {
    match v {
        Value::Int(n) => *n,
        other => panic!("expected Int, got {other:?}"),
    }
}

fn is_err(v: &Value) -> bool {
    matches!(v, Value::Err { .. })
}

fn unique_temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("ok")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("prpl_vm_{tag}_{}_{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("ok");
    dir
}

#[test]
fn os_info_and_env_operations() {
    let mut cfg = VmConfig::default();
    cfg.env_vars
        .insert("PRPL_CFG_K".to_owned(), "cfg_v".to_owned());
    cfg.stdin_lines = Some(vec!["line1".to_owned(), "line2".to_owned()]);
    let mut vm = Vm::new(&cfg);

    for (func, min) in [
        ("pid", 1i64),
        ("ppid", 0),
        ("uid", 0),
        ("gid", 0),
        ("cpu_count", 1),
    ] {
        assert!(as_int(&vm.eval_std_os_ext(func, &[]).expect("ok")) >= min);
    }
    for func in ["hostname", "platform", "arch", "cwd"] {
        assert!(!as_text(&vm.eval_std_os_ext(func, &[]).expect("ok")).is_empty());
    }

    assert_eq!(
        vm.eval_std_os_ext("env", &[txt("PRPL_CFG_K")]),
        Some(txt("cfg_v"))
    );
    assert_eq!(
        vm.eval_std_os_ext("env", &[txt("PRPL_DEFINITELY_MISSING_XYZ")]),
        Some(Value::Null)
    );
    assert_eq!(
        vm.eval_std_os_ext("set_env", &[txt("PRPL_OVR"), txt("v1")]),
        Some(Value::Void)
    );
    assert_eq!(
        vm.eval_std_os_ext("env", &[txt("PRPL_OVR")]),
        Some(txt("v1"))
    );
    let all1 = vm.eval_std_os_ext("env_all", &[]).expect("ok");
    assert_eq!(
        (rec_field(&all1, "PRPL_OVR"), rec_field(&all1, "PRPL_CFG_K")),
        (&txt("v1"), &txt("cfg_v"))
    );

    assert_eq!(
        vm.eval_std_os_ext("unset_env", &[txt("PRPL_OVR")]),
        Some(Value::Void)
    );
    assert_eq!(
        vm.eval_std_os_ext("env", &[txt("PRPL_OVR")]),
        Some(Value::Null)
    );
    if let Value::Record(m) = vm.eval_std_os_ext("env_all", &[]).expect("ok") {
        assert!(!m.contains_key("PRPL_OVR"));
    }
}

#[test]
fn os_io_chdir_and_run_opts() {
    let cfg = VmConfig {
        stdin_lines: Some(vec!["line1".to_owned(), "line2".to_owned()]),
        ..VmConfig::default()
    };
    let mut vm = Vm::new(&cfg);

    assert!(is_err(
        &vm.eval_std_os_ext("chdir", &[txt("/nonexistent_prpl_dir_xyz")])
            .expect("ok")
    ));
    assert_eq!(
        vm.eval_std_os_ext("stdout_write", &[txt("out1")]),
        Some(Value::Void)
    );
    assert_eq!(
        vm.eval_std_os_ext("stderr_write", &[txt("err1")]),
        Some(Value::Void)
    );
    assert_eq!((vm.stdout.as_str(), vm.stderr.as_str()), ("out1", "err1"));
    assert_eq!(
        vm.eval_std_os_ext("stdin_read_all", &[]),
        Some(txt("line1\nline2"))
    );
    assert_eq!(vm.eval_std_os_ext("stdin_read_all", &[]), Some(txt("")));

    let mut env_rec = IndexMap::new();
    env_rec.insert("PRPL_CHILD_VAR".to_owned(), txt("hello_env"));
    let mut opts = IndexMap::new();
    opts.insert("cwd".to_owned(), txt("/tmp"));
    opts.insert("env".to_owned(), Value::Record(env_rec));
    opts.insert("stdin".to_owned(), txt("from_stdin"));
    vm.eval_std_os_ext("set_env", &[txt("PRPL_OVR2"), txt("v2")]);
    let res = vm
        .eval_std_os_ext(
            "run_opts",
            &[
                txt("sh"),
                Value::List(vec![
                    txt("-c"),
                    txt("printf '%s|%s|' \"$PRPL_CHILD_VAR\" \"$PRPL_OVR2\"; cat"),
                ]),
                Value::Record(opts),
            ],
        )
        .expect("ok");
    assert_eq!(
        (rec_field(&res, "exit"), as_text(rec_field(&res, "stdout"))),
        (&Value::Int(0), "hello_env|v2|from_stdin")
    );

    let fail = vm
        .eval_std_os_ext("run_opts", &[txt("/nonexistent_binary_prpl_xyz")])
        .expect("ok");
    assert_eq!(rec_field(&fail, "exit"), &Value::Int(-1));
    assert!(!as_text(rec_field(&fail, "stderr")).is_empty());
    assert_eq!(vm.eval_std_os_ext("unknown", &[]), None);
}

#[test]
fn graph_hypergraph_and_csr_packing() {
    let g0 = eval_std_graph_call("new", &[]).expect("ok");
    assert_eq!(
        eval_std_graph_call("len", std::slice::from_ref(&g0)),
        Some(Value::Int(0))
    );
    let g1 = eval_std_graph_call("add_node", &[g0, txt("a")]).expect("ok");
    let g1 = eval_std_graph_call("add_node", &[g1, txt("a")]).expect("ok");
    assert_eq!(
        eval_std_graph_call("len", std::slice::from_ref(&g1)),
        Some(Value::Int(1))
    );

    let g2 = eval_std_graph_call(
        "add_edge",
        &[g1, Value::List(vec![txt("a"), txt("b")]), Value::Int(5)],
    )
    .expect("ok");
    let g3 = eval_std_graph_call(
        "add_edge",
        &[
            g2,
            Value::List(vec![txt("b"), txt("c"), txt("d")]),
            Value::Int(2),
        ],
    )
    .expect("ok");
    let g4 = eval_std_graph_call("add_node", &[g3, txt("iso")]).expect("ok");
    assert_eq!(
        eval_std_graph_call("len", std::slice::from_ref(&g4)),
        Some(Value::Int(5))
    );

    assert_eq!(
        eval_std_graph_call("neighbors", &[g4.clone(), txt("b")]),
        Some(Value::List(vec![txt("a"), txt("c"), txt("d")]))
    );
    assert_eq!(
        eval_std_graph_call("neighbors", &[g4.clone(), txt("iso")]),
        Some(Value::List(vec![]))
    );
    assert_eq!(
        eval_std_graph_call(
            "affected",
            &[g4.clone(), Value::List(vec![txt("a"), txt("unknown")])]
        ),
        Some(Value::List(vec![txt("a"), txt("b"), txt("c"), txt("d")]))
    );
    assert_eq!(
        eval_std_graph_call("affected", &[g4.clone(), Value::List(vec![txt("iso")])]),
        Some(Value::List(vec![txt("iso")]))
    );

    let packed = eval_std_graph_call("pack", &[g4]).expect("ok");
    assert_eq!(
        (
            rec_field(&packed, "node_count"),
            rec_field(&packed, "edge_count"),
            rec_field(&packed, "incidence_count"),
        ),
        (&Value::Int(5), &Value::Int(2), &Value::Int(5))
    );
    assert_eq!(
        rec_field(&packed, "node_offsets"),
        &Value::List(vec![0, 1, 3, 4, 5, 5].into_iter().map(Value::Int).collect())
    );
    assert_eq!(
        rec_field(&packed, "edge_offsets"),
        &Value::List(vec![0, 2, 5].into_iter().map(Value::Int).collect())
    );
    assert_eq!(eval_std_graph_call("unknown", &[]), None);
}

#[test]
fn fs_ops_and_entries_roundtrip() {
    let root = unique_temp_dir("fs_ops");
    let cfg = VmConfig {
        base_dir: root.clone(),
        ..VmConfig::default()
    };
    let vm = Vm::new(&cfg);
    check_fs_basic_and_bytes(&vm);
    check_fs_listing_and_walk(&vm);
    check_fs_stat_entry(&vm);
    check_fs_symlinks(&vm, &root);
    check_fs_temp_and_remove(&vm, &root);
    let _ = std::fs::remove_dir_all(&root);
}

fn check_fs_basic_and_bytes(vm: &Vm<'_>) {
    assert_eq!(vm.eval_std_fs("mkdir", &[txt("sub")]), Some(Value::Void));
    assert_eq!(
        vm.eval_std_fs("mkdir_all", &[txt("a/b/c")]),
        Some(Value::Void)
    );
    assert_eq!(
        vm.eval_std_fs("is_dir", &[txt("a/b/c")]),
        Some(Value::Bool(true))
    );
    assert_eq!(
        vm.eval_std_fs("exists", &[txt("a/b/c")]),
        Some(Value::Bool(true))
    );
    assert_eq!(
        vm.eval_std_fs("write", &[txt("f.txt"), txt("hi")]),
        Some(Value::Void)
    );
    assert_eq!(
        vm.eval_std_fs("append", &[txt("f.txt"), txt("!")]),
        Some(Value::Void)
    );
    assert_eq!(vm.eval_std_fs("read", &[txt("f.txt")]), Some(txt("hi!")));
    assert_eq!(
        vm.eval_std_fs("is_file", &[txt("f.txt")]),
        Some(Value::Bool(true))
    );
    assert_eq!(
        vm.eval_std_fs("file_size", &[txt("f.txt")]),
        Some(Value::Int(3))
    );
    assert_eq!(
        vm.eval_std_fs("copy", &[txt("f.txt"), txt("f2.txt")]),
        Some(Value::Int(3))
    );
    assert_eq!(
        vm.eval_std_fs("rename", &[txt("f2.txt"), txt("f3.txt")]),
        Some(Value::Void)
    );
    assert_eq!(vm.eval_std_fs("read", &[txt("f3.txt")]), Some(txt("hi!")));

    let bytes = Value::List(vec![Value::Int(0), Value::Int(255)]);
    check_fs_bytes(vm, &bytes);
}

fn check_fs_bytes(vm: &Vm<'_>, bytes: &Value) {
    assert_eq!(
        vm.eval_std_fs("write_bytes", &[txt("bin.dat"), bytes.clone()]),
        Some(Value::Void)
    );
    assert_eq!(
        vm.eval_std_fs("read_bytes", &[txt("bin.dat")]),
        Some(bytes.clone())
    );
    for bad in [
        txt("bad"),
        Value::List(vec![txt("x")]),
        Value::List(vec![Value::Int(256)]),
    ] {
        assert!(is_err(
            &vm.eval_std_fs("write_bytes", &[txt("bin.dat"), bad])
                .expect("ok")
        ));
    }
    assert!(is_err(
        &vm.eval_std_fs("read_bytes", &[txt("no_such_file")])
            .expect("ok")
    ));
}

fn check_fs_listing_and_walk(vm: &Vm<'_>) {
    for (name, body) in [(".hidden", "h"), ("z_last.txt", "z"), ("a_first.txt", "a")] {
        assert_eq!(
            vm.eval_std_fs("write", &[txt(name), txt(body)]),
            Some(Value::Void)
        );
    }
    let names_no_hid = vm
        .eval_std_fs("list_names", &[txt("."), Value::Bool(false)])
        .expect("ok");
    let names_hid = vm
        .eval_std_fs("list_names", &[txt("."), Value::Bool(true)])
        .expect("ok");
    if let (Value::List(a), Value::List(b)) = (&names_no_hid, &names_hid) {
        assert!(!a.contains(&txt(".hidden")) && b.contains(&txt(".hidden")));
        let ia = a.iter().position(|x| x == &txt("a_first.txt")).expect("ok");
        let iz = a.iter().position(|x| x == &txt("z_last.txt")).expect("ok");
        assert!(ia < iz);
    }
    assert_eq!(
        vm.eval_std_fs("list_names", &[txt("no_such_dir")]),
        Some(Value::List(vec![]))
    );

    let mut wopts = IndexMap::new();
    wopts.insert("globs".to_owned(), Value::List(vec![txt("*.txt")]));
    wopts.insert("hidden".to_owned(), Value::Bool(true));
    wopts.insert("no_ignore".to_owned(), Value::Bool(true));
    let walked = vm
        .eval_std_fs("walk_opts", &[txt("."), Value::Record(wopts)])
        .expect("ok");
    assert!(matches!(walked, Value::List(ref xs) if xs.len() >= 2));
    assert!(matches!(
        vm.eval_std_fs("is_stdin_pipe", &[]),
        Some(Value::Bool(_))
    ));
    assert!(matches!(
        vm.eval_std_fs("is_stdout_tty", &[]),
        Some(Value::Bool(_))
    ));
}

fn check_fs_stat_entry(vm: &Vm<'_>) {
    assert_eq!(
        vm.eval_std_fs("chmod", &[txt("f.txt"), Value::Int(0o755)]),
        Some(Value::Void)
    );
    let st_exec = vm
        .eval_std_fs("stat_entry", &[txt("f.txt"), Value::Bool(false)])
        .expect("ok");
    assert_eq!(
        (
            as_text(rec_field(&st_exec, "name")),
            as_text(rec_field(&st_exec, "kind")),
            rec_field(&st_exec, "is_exec"),
            rec_field(&st_exec, "size"),
        ),
        ("f.txt", "file", &Value::Bool(true), &Value::Int(3))
    );
    assert_eq!(as_int(rec_field(&st_exec, "mode")) & 0o777, 0o755);
    let uid_i = as_int(rec_field(&st_exec, "uid"));
    assert!(uid_i >= 0 && as_int(rec_field(&st_exec, "gid")) >= 0);
    assert_ne!(as_text(rec_field(&st_exec, "user")), uid_i.to_string());
    assert!(!as_text(rec_field(&st_exec, "group")).is_empty());
    for (field, min) in [
        ("nlink", 1),
        ("mtime", 1),
        ("atime", 1),
        ("ctime", 1),
        ("inode", 1),
        ("blocks", 0),
    ] {
        assert!(as_int(rec_field(&st_exec, field)) >= min);
    }

    let st_dir = vm
        .eval_std_fs("stat_entry", &[txt("sub"), Value::Bool(false)])
        .expect("ok");
    assert_eq!(
        (
            as_text(rec_field(&st_dir, "kind")),
            rec_field(&st_dir, "is_exec")
        ),
        ("dir", &Value::Bool(false))
    );
    assert_eq!(vm.eval_std_fs("chmod", &[txt("f.txt")]), Some(Value::Void));
    let st_noexec = vm
        .eval_std_fs("stat_entry", &[txt("f.txt"), Value::Bool(false)])
        .expect("ok");
    assert_eq!(rec_field(&st_noexec, "is_exec"), &Value::Bool(false));
}

fn check_fs_symlinks(vm: &Vm<'_>, root: &Path) {
    let target_file = root.join("f.txt").to_string_lossy().into_owned();
    let target_dir = root.join("sub").to_string_lossy().into_owned();
    for (tgt, lnk) in [
        (target_file.as_str(), "lnk_f"),
        (target_dir.as_str(), "lnk_d"),
        ("/nonexistent_tgt_prpl", "lnk_bad"),
    ] {
        assert_eq!(
            vm.eval_std_fs("symlink", &[txt(tgt), txt(lnk)]),
            Some(Value::Void)
        );
    }
    assert_eq!(
        vm.eval_std_fs("readlink", &[txt("lnk_f")]),
        Some(txt(&target_file))
    );
    assert!(
        as_text(&vm.eval_std_fs("canonicalize", &[txt("lnk_f")]).expect("ok")).ends_with("f.txt")
    );

    let sl_f = vm
        .eval_std_fs("stat_entry", &[txt("lnk_f"), Value::Bool(false)])
        .expect("ok");
    assert_eq!(
        (
            as_text(rec_field(&sl_f, "kind")),
            rec_field(&sl_f, "is_broken"),
            rec_field(&sl_f, "links_dir"),
            as_text(rec_field(&sl_f, "link_target")),
        ),
        (
            "symlink",
            &Value::Bool(false),
            &Value::Bool(false),
            target_file.as_str()
        )
    );
    let sl_d = vm
        .eval_std_fs("stat_entry", &[txt("lnk_d"), Value::Bool(false)])
        .expect("ok");
    let sl_bad = vm
        .eval_std_fs("stat_entry", &[txt("lnk_bad"), Value::Bool(false)])
        .expect("ok");
    let sl_follow = vm
        .eval_std_fs("stat_entry", &[txt("lnk_f"), Value::Bool(true)])
        .expect("ok");
    assert_eq!(rec_field(&sl_d, "links_dir"), &Value::Bool(true));
    assert_eq!(rec_field(&sl_bad, "is_broken"), &Value::Bool(true));
    assert_eq!(as_text(rec_field(&sl_follow, "kind")), "file");
    assert_eq!(
        vm.eval_std_fs("stat_entry", &[txt("missing"), Value::Bool(false)]),
        Some(Value::Null)
    );

    let entries_raw = vm
        .eval_std_fs("list_entries", &[txt("."), Value::Bool(false)])
        .expect("ok");
    let entries_follow = vm
        .eval_std_fs("list_entries", &[txt("."), Value::Bool(true)])
        .expect("ok");
    if let (Value::List(a), Value::List(b)) = (&entries_raw, &entries_follow) {
        assert!(a.len() > b.len());
    }
    assert_eq!(
        vm.eval_std_fs("list_entries", &[txt("missing"), Value::Bool(false)]),
        Some(Value::List(vec![]))
    );
}

fn check_fs_temp_and_remove(vm: &Vm<'_>, root: &Path) {
    assert!(!as_text(&vm.eval_std_fs("temp_dir", &[]).expect("ok")).is_empty());
    for (pref, needle) in [("prpl_ut_", "prpl_ut_"), ("", "prpl_")] {
        let tf = as_text(&vm.eval_std_fs("temp_file", &[txt(pref)]).expect("ok")).to_owned();
        assert!(Path::new(&tf).exists() && tf.contains(needle));
        let _ = std::fs::remove_file(&tf);
    }
    for (op, rel) in [
        ("remove", "f3.txt"),
        ("remove", "sub"),
        ("remove_all", "a"),
        ("remove_all", "f.txt"),
    ] {
        assert_eq!(vm.eval_std_fs(op, &[txt(rel)]), Some(Value::Void));
        assert!(!root.join(rel).exists());
    }
    assert_eq!(vm.eval_std_fs("unknown_op", &[]), None);
}
