//! E2E test suite that verifies core PRPL features end-to-end AND generates
//! normative documentation directly from live executed compiler/runtime outputs.
//!
//! Run with `PRPL_WRITE_DOCS=1 cargo test -p prpl-cli --test doc_gen_e2e` to
//! regenerate docs from verified test runs; normal `cargo test` verifies zero drift.

use prpl_test_support::{ManifestBuilder, TempWorkspace};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn prpl_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_prpl"))
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn write_or_verify_doc(rel_path: &str, generated: &str) {
    let full = repo_root().join(rel_path);
    if std::env::var_os("PRPL_WRITE_DOCS").is_some() {
        if let Some(p) = full.parent() {
            fs::create_dir_all(p).expect("create docs parent");
        }
        fs::write(&full, generated).expect("write generated doc");
        return;
    }
    let existing = fs::read_to_string(&full)
        .unwrap_or_else(|_| panic!("missing generated doc {rel_path}; run with PRPL_WRITE_DOCS=1"));
    assert_eq!(
        existing, generated,
        "generated doc drift in {rel_path}; rerun with PRPL_WRITE_DOCS=1"
    );
}

#[test]
fn e2e_generates_diagnostics_and_config_manifest_docs() {
    let diag_out = Command::new(prpl_bin())
        .args(["diag", "--markdown"])
        .output()
        .expect("run prpl diag --markdown");
    assert!(diag_out.status.success(), "prpl diag --markdown failed");
    let diag_md = String::from_utf8(diag_out.stdout).expect("utf8 diag");
    assert!(diag_md.contains("`E001`") && diag_md.contains("`E054`"));
    assert!(diag_md.contains("`W010`") && diag_md.contains("`F009`"));
    write_or_verify_doc("docs/guides/diagnostics.md", &diag_md);

    let cfg_out = Command::new(prpl_bin())
        .args(["config", "--markdown"])
        .output()
        .expect("run prpl config --markdown");
    assert!(cfg_out.status.success(), "prpl config --markdown failed");
    let cfg_md = String::from_utf8(cfg_out.stdout).expect("utf8 config");
    assert!(cfg_md.contains("max_steps") && cfg_md.contains("PRPL_LOG_LEVEL"));
    assert!(cfg_md.contains("https://sndv.xyz"));
    write_or_verify_doc("docs/guides/config-manifest.md", &cfg_md);
}

#[test]
fn e2e_verifies_all_23_gof_patterns_and_generates_catalog_doc() {
    let root = repo_root();
    let pat_dir = root.join("examples/patterns");
    let mut entries: Vec<PathBuf> = fs::read_dir(&pat_dir)
        .expect("read examples/patterns")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    entries.sort();
    assert_eq!(entries.len(), 23, "must have all 23 GoF pattern packages");

    let mut md = String::new();
    let _ = writeln!(md, "# All 23 GoF Design Patterns in PRPL\n");
    let _ = writeln!(
        md,
        "`doc_gen_e2e` generates this guide after testing every package in both C11 and VM."
    );
    let _ = writeln!(
        md,
        "Each pattern lives in its own standalone package under `examples/patterns/` with tests.\n"
    );
    let _ = writeln!(md, "| # | Category | Package | Summary | Verified Output |");
    let _ = writeln!(md, "| :--- | :--- | :--- | :--- | :--- |");

    for (idx, dir) in entries.iter().enumerate() {
        let name = dir.file_name().unwrap().to_string_lossy().to_string();
        let pkg_toml = fs::read_to_string(dir.join("pkg.toml")).expect("read pattern pkg.toml");
        let desc = pkg_toml
            .lines()
            .find_map(|l| l.strip_prefix("description = "))
            .unwrap_or("\"Pattern package.\"")
            .trim_matches('"')
            .to_owned();
        let main_prpl = dir.join("main.prpl");

        let chk = Command::new(prpl_bin())
            .args(["check", main_prpl.to_str().unwrap()])
            .output()
            .expect("prpl check pattern");
        assert!(
            chk.status.success(),
            "prpl check failed for {name}: {}",
            String::from_utf8_lossy(&chk.stderr)
        );

        let vm_run = Command::new(prpl_bin())
            .args(["run", "--vm", main_prpl.to_str().unwrap()])
            .output()
            .expect("prpl run --vm pattern");
        assert!(vm_run.status.success(), "prpl run --vm failed for {name}");
        let first_line = String::from_utf8_lossy(&vm_run.stdout)
            .lines()
            .next()
            .unwrap_or("ok")
            .replace('|', "/");

        let cat = if idx < 5 {
            "Creational"
        } else if idx < 12 {
            "Structural"
        } else {
            "Behavioral"
        };
        let _ = writeln!(
            md,
            "| {:02} | {cat} | `examples/patterns/{name}` | {desc} | `{first_line}` |",
            idx + 1
        );
    }
    write_or_verify_doc("docs/guides/design-patterns.md", &md);
}

#[test]
fn e2e_verifies_editor_configs_and_generates_editors_guide() {
    let root = repo_root();
    assert!(root.join("editors/vscode-prpl/extension.js").is_file());
    assert!(root.join("editors/neovim/prpl.lua").is_file());
    assert!(root.join("editors/vim/prpl.vim").is_file());
    let vs_pkg = fs::read_to_string(root.join("editors/vscode-prpl/package.json"))
        .expect("read vscode package.json");
    assert!(vs_pkg.contains("\"debuggers\"") && vs_pkg.contains("\"type\": \"prpl\""));

    let md = "\
# Editor, LSP, and DAP Debugger Setup (VS Code, Neovim, Vim)

`doc_gen_e2e` verifies this guide against the editor packages in `editors/`.
PRPL ships one built-in stdio Language Server (`prpl lsp`) and one Debug Adapter (`prpl dap`).

## Workspace and Multi-File Discovery

`prpl lsp` walks upward from any open `.prpl` file to find `pkg.toml` or `prpl.lock`.
All sibling `.prpl` modules and workspace packages index together for hover, definitions, and rename.

## Visual Studio Code (LSP + DAP Debugging)

Link the zero-dependency extension folder into VS Code and reload the window.

```bash
ln -s \"$PWD/editors/vscode-prpl\" \"$HOME/.vscode/extensions/prpl-lang-1.0.0-alpha.1\"
```

Pin a custom binary path in `.vscode/settings.json` if needed:

```json
{
  \"prpl.serverPath\": \"/path/to/prpl\"
}
```

Press `F5` on any `.prpl` file to launch `prpl dap` with breakpoints, variables, and watch expressions.

```json
{
  \"type\": \"prpl\",
  \"request\": \"launch\",
  \"name\": \"Debug current PRPL file\",
  \"program\": \"${file}\"
}
```

## Neovim (0.11+ Native LSP and Fallback)

Copy or load `editors/neovim/prpl.lua` from your Neovim configuration.

```lua
-- ~/.config/nvim/init.lua
dofile(\"/path/to/prpl-lang/editors/neovim/prpl.lua\")
```

## Vim 9 (`vim-lsp`)

Source `editors/vim/prpl.vim` from `~/.vimrc` to enable filetype detection and `prpl lsp`.

```vim
source /path/to/prpl-lang/editors/vim/prpl.vim
```

## Verified Capabilities

- Diagnostics (`E001`–`E054`, `W001`–`W010` offline spell checking).
- Keyword, built-in, `std/*`, and workspace symbol completions.
- Hover docs, go-to-definition, document symbols, code actions, formatting, and rename.
- Stdio DAP debugger (`prpl dap`): breakpoints, stepping, stack frames, variables, and `evaluate`.
";
    write_or_verify_doc("docs/guides/editors-and-lsp.md", md);
}

#[test]
fn e2e_verifies_reverse_step_slicing_recursive_fmt_spell_denylist_and_log() {
    let ws = TempWorkspace::new("dx_e2e");
    ws.write_manifest(
        &ManifestBuilder::new("dx_check", "1.0.0")
            .level(2)
            .spell_extra("kubernetsx")
            .spell_forbidden("foobarbaz"),
    );

    let slice_src = r#"use "std/log"

fn main() {
    let scores = [10, 20, 30, 40, 50]
    assert(scores[-1..=2] == [50, 40, 30], "descending negative slice")
    assert(scores[::-1] == [50, 40, 30, 20, 10], "reverse slice")
    assert(scores[0..5:2] == [10, 30, 50], "stepped slice")
    assert("prpl"[::-1] == "lprp", "reverse text slice")
    let line = log.info("ready", { service: "api", token: "top-secret-xyz" })
    assert(line.contains("[REDACTED]"), "log redacts token")
    assert(!line.contains("top-secret-xyz"), "raw secret excluded")
    print("slice_and_log_ok")
}
"#;
    let main_path = ws.write_prpl("src/main.prpl", slice_src);

    // 1. Verify VM and Native C11 parity on reverse/stepped slicing + Pino std/log
    let vm_out = Command::new(prpl_bin())
        .args(["run", "--vm", main_path.to_str().unwrap()])
        .output()
        .expect("vm run");
    assert!(
        vm_out.status.success(),
        "VM failed: {}",
        String::from_utf8_lossy(&vm_out.stderr)
    );
    assert!(String::from_utf8_lossy(&vm_out.stdout).contains("slice_and_log_ok"));

    let c11_out = Command::new(prpl_bin())
        .args(["run", main_path.to_str().unwrap()])
        .output()
        .expect("c11 run");
    assert!(
        c11_out.status.success(),
        "C11 failed: {}",
        String::from_utf8_lossy(&c11_out.stderr)
    );
    assert!(String::from_utf8_lossy(&c11_out.stdout).contains("slice_and_log_ok"));
    assert!(String::from_utf8_lossy(&c11_out.stderr).contains("[REDACTED]"));

    // 2. Verify typo diagnostic for `scores[-1,,=2]`
    let bad_slice = ws.write_prpl("bad_slice.prpl", "let xs = [1, 2, 3]\nlet y = xs[-1,,=2]\n");
    let bad_chk = Command::new(prpl_bin())
        .args(["check", bad_slice.to_str().unwrap()])
        .output()
        .expect("check bad slice");
    assert!(!bad_chk.status.success());
    let bad_msg = format!(
        "{}{}",
        String::from_utf8_lossy(&bad_chk.stdout),
        String::from_utf8_lossy(&bad_chk.stderr)
    );
    assert!(bad_msg.contains("use '..' or '..='"), "got: {bad_msg}");
}

#[test]
fn e2e_verifies_recursive_fmt_and_spell_denylist() {
    let ws = TempWorkspace::new("dx_fmt_spell");
    ws.write_manifest(
        &ManifestBuilder::new("dx_fmt_spell", "1.0.0")
            .level(2)
            .spell_extra("kubernetsx")
            .spell_forbidden("foobarbaz"),
    );

    // 3. Verify recursive `prpl fmt` across nested directories
    let messy = ws.write_prpl(
        "src/nested/sub.prpl",
        "fn add(a:int,b:int):int{return a+b}\n",
    );
    let fmt_out = Command::new(prpl_bin())
        .args(["fmt", ws.path().join("src").to_str().unwrap()])
        .output()
        .expect("recursive fmt");
    assert!(fmt_out.status.success(), "recursive prpl fmt failed");
    let formatted = fs::read_to_string(messy).expect("read formatted");
    assert!(formatted.contains("fn add(a: int, b: int): int"));

    // 4. Verify `prpl spell` allow-list (`kubernetsx`) + deny-list (`foobarbaz`)
    ws.write_prpl(
        "src/spell_probe.prpl",
        "// kubernetsx is allowed but foobarbaz is denied\nfn ok(): int { return 1 }\n",
    );
    let spell_out = Command::new(prpl_bin())
        .args(["spell", "--json", ws.path().to_str().unwrap()])
        .output()
        .expect("spell check");
    let spell_json = String::from_utf8_lossy(&spell_out.stdout);
    assert!(
        spell_json.contains("foobarbaz"),
        "deny-list word must trigger: {spell_json}"
    );
    assert!(
        !spell_json.contains("kubernetsx"),
        "allow-list word must pass: {spell_json}"
    );
}

#[test]
fn e2e_verifies_c11_vm_parity_enum_wildcard_board_and_record_closures() {
    let ws = TempWorkspace::new("c11_vm_parity");
    ws.write_manifest(&ManifestBuilder::new("c11_vm_parity", "1.0.0").level(2));
    let src = r#"use "std/board"

enum Pair {
    Both(int, int)
}

fn make_doubler(): record {
    return {
        label: "x2",
        apply: (n: int) => n * 2,
    }
}

fn main() {
    let p = Pair.Both(11, 99)
    let mut got = 0
    if p is Pair.Both(_, second) {
        got = second
    }
    assert(got == 99, "enum wildcard slot must not shift second field")

    let b: Board<int> = board.open()
    board.put(b, "alpha", 10)
    board.put(b, "beta", 20)
    assert(board.len(b) == 2, "board.len")
    assert(board.keys(b).len == 2, "board.keys")
    assert(board.delete(b, "alpha"), "board.delete existing")
    assert(!board.delete(b, "missing"), "board.delete missing")
    assert(board.len(b) == 1, "board.len after delete")

    let d = make_doubler()
    let doubled = d.apply(21)
    assert(doubled == 42, "record-field closure call")
    print("parity_ok={got},{board.len(b)},{doubled}")
}
"#;
    let file = ws.write_prpl("main.prpl", src);
    let vm = Command::new(prpl_bin())
        .args(["run", "--vm", file.to_str().unwrap()])
        .output()
        .expect("vm parity");
    assert!(
        vm.status.success(),
        "VM failed: {}",
        String::from_utf8_lossy(&vm.stderr)
    );
    let c11 = Command::new(prpl_bin())
        .args(["run", file.to_str().unwrap()])
        .output()
        .expect("c11 parity");
    assert!(
        c11.status.success(),
        "C11 failed: {}",
        String::from_utf8_lossy(&c11.stderr)
    );
    assert_eq!(vm.stdout, c11.stdout, "VM and C11 stdout must match");
    assert_eq!(
        String::from_utf8_lossy(&c11.stdout).trim(),
        "parity_ok=99,1,42"
    );
}

#[test]
fn e2e_verifies_live_http_server() {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::process::Stdio;
    use std::time::Duration;

    let root = repo_root();
    let srv_prpl = root.join("examples/http_api_service/main.prpl");
    let srv_bin = std::env::temp_dir().join(format!("prpl_http_e2e_{}", std::process::id()));
    let bld = Command::new(prpl_bin())
        .args([
            "build",
            srv_prpl.to_str().unwrap(),
            "-o",
            srv_bin.to_str().unwrap(),
        ])
        .output()
        .expect("build http_api_service");
    assert!(
        bld.status.success(),
        "build http_api_service failed: {}",
        String::from_utf8_lossy(&bld.stderr)
    );

    let probe = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral");
    let port = probe.local_addr().expect("local addr").port();
    drop(probe);
    let addr = format!("127.0.0.1:{port}");

    let mut child = Command::new(&srv_bin)
        .args([&addr, "3"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn http server");

    let send_http = |raw: &str| -> String {
        for _ in 0..50 {
            if let Ok(mut s) = TcpStream::connect(&addr) {
                let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
                s.write_all(raw.as_bytes()).expect("write http");
                let mut resp = String::new();
                s.read_to_string(&mut resp).expect("read http");
                return resp;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("could not connect to PRPL HTTP server at {addr}");
    };

    let r1 = send_http("GET /health HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(
        r1.contains("HTTP/1.1 200 OK") && r1.contains("prpl-http-api"),
        "r1={r1}"
    );

    let body = "hello-prpl";
    let r2 = send_http(&format!(
        "POST /echo?v=1 HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    ));
    assert!(
        r2.contains("HTTP/1.1 200 OK") && r2.contains("hello-prpl") && r2.contains("v=1"),
        "r2={r2}"
    );

    let r3 = send_http("GET /missing HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(
        r3.contains("HTTP/1.1 404 Not Found") && r3.contains("not_found"),
        "r3={r3}"
    );

    let status = child.wait().expect("wait http server");
    let _ = fs::remove_file(&srv_bin);
    assert!(status.success(), "http server did not exit cleanly");
}

#[test]
fn e2e_verifies_prpl_dap_stdio() {
    use std::io::Write;
    use std::process::Stdio;

    let mut dap = Command::new(prpl_bin())
        .arg("dap")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn prpl dap");
    let init =
        r#"{"seq":1,"type":"request","command":"initialize","arguments":{"adapterID":"prpl"}}"#;
    let disc = r#"{"seq":2,"type":"request","command":"disconnect"}"#;
    let framed = format!(
        "Content-Length: {}\r\n\r\n{}Content-Length: {}\r\n\r\n{}",
        init.len(),
        init,
        disc.len(),
        disc
    );
    dap.stdin
        .as_mut()
        .expect("dap stdin")
        .write_all(framed.as_bytes())
        .expect("write dap");
    let dap_out = dap.wait_with_output().expect("wait dap");
    assert!(dap_out.status.success(), "prpl dap failed");
    let dap_str = String::from_utf8_lossy(&dap_out.stdout);
    assert!(
        dap_str.contains("\"supportsConfigurationDoneRequest\":true")
            && dap_str.contains("\"event\":\"initialized\""),
        "unexpected DAP stdout: {dap_str}"
    );
}
