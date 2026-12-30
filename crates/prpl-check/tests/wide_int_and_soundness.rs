#![forbid(unsafe_code)]
//! Targeted tests for `wide_int.rs`, `soundness/calls.rs`, `soundness/stmt.rs`,
//! `soundness/indexed.rs`, and `lib.rs::all_stdlib_builtin_names`.

use prpl_check::{all_stdlib_builtin_names, check_program};
use prpl_syntax::parse;

fn diags_for(src: &str) -> Vec<prpl_diag::Diagnostic> {
    let parsed = parse(src, "test.prpl");
    assert!(
        parsed.diags.is_empty(),
        "parse failed for `{src}`: {:?}",
        parsed.diags
    );
    check_program(&parsed.program, "test.prpl").diags
}

#[test]
fn all_stdlib_builtin_names_includes_builtins_and_module_members() {
    let names = all_stdlib_builtin_names();
    assert!(!names.is_empty());
    assert!(names.iter().any(|n| n == "len"));
    assert!(names.iter().any(|n| n.contains('.')));
}

#[test]
fn wide_int_checker_accepts_in_range_and_rejects_out_of_range_and_untyped() {
    let ok_src = "\
type Big = i128
fn id(p: Big): Big {
    let x: Big = 0x1_0000_0000_0000_0000
    let y: Big = x + 0x1_0000_0000_0000_0000
    let z: Big = 0x1_0000_0000_0000_0000 + x
    let c: Big = id(0x1_0000_0000_0000_0000) + 0x1_0000_0000_0000_0000
    let _ = y
    let _ = z
    let _ = c
    return 0x1_0000_0000_0000_0000
}
";
    let ok = diags_for(ok_src);
    assert!(ok.is_empty(), "expected no diags, got: {ok:?}");

    let too_big = "0x1_0000_0000_0000_0000_0000_0000_0000_0000";
    let wide = "0x1_0000_0000_0000_0000";

    // Each snippet must produce at least one diagnostic from wide_int checking.
    let bad_cases = [
        format!("let a: i128 = {too_big}"),
        format!("let a = {wide}"),
        format!("let a = {wide}<px>"),
        format!("fn f(): i128 {{ return {too_big} }}"),
        format!("fn f(p: i128): i128 {{ let mut y: i128 = 0\n y = {too_big}\n return y }}"),
        format!("fn f(p: i128): void {{ let _ = p }}\n f({too_big})"),
        format!("fn f(p: i128): i128 {{ return p + {too_big} }}"),
        format!("fn f(p: i128): i128 {{ return {too_big} + p }}"),
        format!("let x = (0 as i128) + {too_big}"),
        format!("fn g(): i128 {{ return 0 as i128 }}\n let x = g() + {too_big}"),
        format!("let x = ({wide} == 0) ? 1 : 2"),
        format!("let x: i128 = true ? {too_big} : 0"),
        format!("let x: i128 = false ? 0 : {too_big}"),
        format!("if {wide} == 0 {{ let _ = 1 }}"),
        format!("if true {{ let _ = {wide} }}"),
        format!("if false {{ let _ = 1 }} else {{ let _ = {wide} }}"),
        format!("if false {{ let _ = 1 }} else if {wide} == 0 {{ let _ = 2 }}"),
        format!("fn f(): void {{ yield {wide} }}"),
        format!("fn f(): void {{ defer {wide} }}"),
        format!("fn f(): void {{ exit `{wide}`\n let _ = {wide} }}"),
        format!("for x in 0..{wide} {{ let _ = x }}"),
        format!("for {wide} == 0 {{ stop }}"),
        format!("for {{ let _ = {wide}\n stop }}"),
        format!("test `t` {{ let _ = {wide} }}"),
        format!("prove `p` {{ let _ = {wide} }}"),
        format!("let xs = [{wide}]"),
        format!("let r = {{ a: {wide} }}"),
        format!("let s = `${{{wide}}}`"),
        format!("let r = {wide}..1"),
        format!("let p = {wide} |> len"),
        format!("let o = {wide} or 1"),
        format!("let o = null or {wide}"),
        format!("let f = ({wide}).a"),
        format!("let arr = [1]\n let v = arr[{wide}]"),
        format!("let v = ({wide})[0]"),
        format!("let l = () => {wide}"),
        format!("let l = () => {{ let _ = {wide} }}"),
    ];

    for case in bad_cases {
        let diags = diags_for(&case);
        assert!(
            !diags.is_empty(),
            "expected wide_int diagnostic for:\n{case}"
        );
    }
}

#[test]
fn soundness_infers_sys_fs_net_http_and_os_std_calls() {
    let src = "\
use `std/path`
use `std/fs`
use `std/net`
use `std/http`
use `std/os`

fn exercise(): void {
    let b: bool = path.is_abs(`/`)
    let parts: text[] = path.split(`/a/b`)
    let joined: text = path.join(`a`, `b`)
    let tmp: text = fs.temp_dir()
    net.tcp_close(1)
    let fd: int = net.tcp_listen(`0.0.0.0:0`) or 0
    let data: text = net.tcp_read(fd, 8) or ``
    let hosts: text[] = net.dns_lookup(`localhost`) or []
    let pkt = net.udp_recv_from(fd) or null
    fs.mkdir(`d`) or return
    let copied: int = fs.copy(`a`, `b`) or 0
    let bytes: int[] = fs.read_bytes(`a`) or []
    let link: text = fs.readlink(`a`) or ``
    let resp = http.get(`http://example.com`) or null
    let url: text = http.url_format(`a`)
    let frame: int[] = http.ws_frame_encode(1, `hi`)
    let pid: int = os.pid()
    let host: text = os.hostname()
    let cwd: text = os.cwd() or ``
    os.chdir(`/`) or return
    os.set_env(`K`, `V`)
    let _ = { b: b, parts: parts, joined: joined, tmp: tmp, data: data, hosts: hosts, pkt: pkt, copied: copied, bytes: bytes, link: link, resp: resp, url: url, frame: frame, pid: pid, host: host, cwd: cwd }
}
";
    let diags = diags_for(src);
    assert!(diags.is_empty(), "unexpected diags: {diags:?}");

    // Mismatched return types must be rejected, proving each arm returns its real SoundTy.
    let mismatches = [
        "use `std/path`\nlet x: int = path.is_abs(`/`)",
        "use `std/path`\nlet x: int = path.split(`/a`)",
        "use `std/path`\nlet x: int = path.join(`a`, `b`)",
        "use `std/fs`\nlet x: int = fs.temp_dir()",
        "use `std/net`\nlet x: int = net.tcp_close(1)",
        "use `std/net`\nnet.tcp_listen(`0:0`)",
        "use `std/net`\nnet.tcp_read(1, 4)",
        "use `std/net`\nnet.dns_lookup(`a`)",
        "use `std/net`\nnet.udp_recv_from(1)",
        "use `std/fs`\nfs.mkdir(`a`)",
        "use `std/fs`\nfs.copy(`a`, `b`)",
        "use `std/fs`\nfs.read_bytes(`a`)",
        "use `std/fs`\nfs.readlink(`a`)",
        "use `std/http`\nhttp.get(`http://x`)",
        "use `std/http`\nlet x: int = http.url_format(`a`)",
        "use `std/http`\nlet x: text = http.ws_frame_encode(1, `a`)",
        "use `std/os`\nlet x: text = os.pid()",
        "use `std/os`\nlet x: int = os.hostname()",
        "use `std/os`\nos.cwd()",
        "use `std/os`\nos.chdir(`/`)",
        "use `std/os`\nlet x: int = os.set_env(`A`, `B`)",
    ];
    for case in mismatches {
        let diags = diags_for(case);
        assert!(
            !diags.is_empty(),
            "expected mismatch/unhandled diag for:\n{case}"
        );
    }
}

#[test]
fn soundness_checks_void_return_and_optional_or_null_record_indexing() {
    let bad_ret = diags_for("fn f(): bool { return }");
    assert!(!bad_ret.is_empty());

    let ok_void_lambda = diags_for("let f = () => { return }\nlet _ = f");
    assert!(ok_void_lambda.is_empty(), "{ok_void_lambda:?}");

    let ok_opt_idx = diags_for(
        "fn f(opt: { a: int }?): int? { return opt[`a`] }\nfn g(n: null): null { return n[`a`] }",
    );
    assert!(ok_opt_idx.is_empty(), "{ok_opt_idx:?}");

    let bad_opt_idx = diags_for("fn f(opt: { a: int }?): int { return opt[`a`] }");
    assert!(!bad_opt_idx.is_empty());
}
