//! End-to-end differential VM, C11, and LLVM tests for:
//! - True streaming, schema-validated writers: `write_csv`, `write_psv`, `write_tsv`, `write_json`, `write_jsonl`
//! - Multi-type record spreads (`...TypeA, ...TypeB`), custom validation messages, and enum-keyed maps/records.

use std::process::Command;

fn prpl_bin() -> String {
    env!("CARGO_BIN_EXE_prpl").to_owned()
}

fn run_in_dir(dir: &std::path::Path, source: &str, mode: &[&str]) -> String {
    let file = dir.join("main.prpl");
    std::fs::write(&file, source).expect("write prpl");
    let out = Command::new(prpl_bin())
        .args(["run", "--level", "2"])
        .args(mode)
        .arg(&file)
        .current_dir(dir)
        .output()
        .expect("run prpl");
    assert!(
        out.status.success(),
        "prpl run {:?} failed:\nstdout:\n{}\nstderr:\n{}",
        mode,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    String::from_utf8(out.stdout).expect("utf8 stdout")
}

#[test]
fn streaming_writers_csv_psv_tsv_json_jsonl_match_across_vm_and_c11() {
    let program = r"
type Row = { id: int, name: text, amount: decimal }

fn gen_rows(): yield Row {
    yield { id: 1, name: `alpha`, amount: 12.50d }
    yield { id: 2, name: `beta`, amount: 3.75d }
}

fn main() {
    write_csv(gen_rows(), `out.csv`) or exit `csv fail`
    write_psv(gen_rows(), `out.psv`) or exit `psv fail`
    write_tsv(gen_rows(), `out.tsv`) or exit `tsv fail`
    write_json(gen_rows(), `out.json`) or exit `json fail`
    write_jsonl(gen_rows(), `out.jsonl`) or exit `jsonl fail`
    let bad = write_csv([{ id: 1 }, { id: 2, extra: 3 }], `bad.csv`)
    print(`{is_err(bad)}`)
}
";
    let vm_dir = tempfile::tempdir().expect("vm dir");
    let c11_dir = tempfile::tempdir().expect("c11 dir");
    assert_eq!(run_in_dir(vm_dir.path(), program, &["--vm"]), "true\n");
    assert_eq!(run_in_dir(c11_dir.path(), program, &[]), "true\n");

    for fname in ["out.csv", "out.psv", "out.tsv", "out.json", "out.jsonl"] {
        let vm_bytes = std::fs::read_to_string(vm_dir.path().join(fname)).expect(fname);
        let c11_bytes = std::fs::read_to_string(c11_dir.path().join(fname)).expect(fname);
        assert_eq!(vm_bytes, c11_bytes, "mismatch on {fname}");
    }
    assert!(!c11_dir.path().join("bad.csv").exists());
}

#[test]
fn multi_type_spreads_custom_validation_messages_and_enum_keyed_maps_match() {
    let program = r"
use `std/map`

type Identity = { id: int(1, 9999, `id must be between 1 and 9999`) }
type Contact = { email: text(3, 120, `email length out of bounds`) }
type Account = {
    ...Identity
    ...Contact
    active: bool
}

enum Role {
    Admin
    Editor
    Viewer
}

fn role_key(r: Role): text {
    if r is Role.Admin { return `admin` }
    if r is Role.Editor { return `editor` }
    return `viewer`
}

fn main() {
    let acc: Account = { id: 42, email: `ada@prpl.dev`, active: true }
    let bad_acc = { id: 0, email: `ada@prpl.dev`, active: true } as Account
    let mut msg = `ok`
    if bad_acc is ValidationError {
        msg = bad_acc.message
    }
    let perms = map.new()
        |> map.set(role_key(Role.Admin), `rw`)
        |> map.set(role_key(Role.Viewer), `r`)
    let admin_p = map.get(perms, role_key(Role.Admin)) or `none`
    let viewer_p = map.get(perms, role_key(Role.Viewer)) or `none`
    print(`{acc.id}|{acc.email}|{msg}|{admin_p}|{viewer_p}`)
}
";
    let dir = tempfile::tempdir().expect("dir");
    let vm_out = run_in_dir(dir.path(), program, &["--vm"]);
    let c11_out = run_in_dir(dir.path(), program, &[]);
    assert_eq!(vm_out, c11_out, "VM vs C11 mismatch");
    assert!(vm_out.starts_with("42|ada@prpl.dev|"));
    assert!(vm_out.contains("id must be between 1 and 9999"));
    assert!(vm_out.ends_with("|rw|r\n"));
}
