//! Wave 8B VM vs C11 bit-exact standard library parity tests (Tasks 7.1–7.8).

mod common;
use common::run_cmd_retry;
use prpl_backend::BackendAdapter;
use prpl_backend_c11::{C11Backend, compile_c11_to_binary};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::process::Command;
use tempfile::tempdir;

fn run_vm(source: &str) -> String {
    let parsed = parse(source, "wave8_parity.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let cfg = VmConfig {
        max_steps: u64::MAX,
        ..VmConfig::default()
    };
    let res = run_program(&parsed.program, &cfg);
    assert!(res.fault.is_none(), "VM fault: {:?}", res.fault);
    res.stdout
}

fn run_c11(source: &str) -> String {
    let parsed = parse(source, "wave8_parity.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "wave8_parity.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let c_src = C11Backend.emit(&pir).expect("emit c11");
    let dir = tempdir().expect("tempdir");
    let bin = dir.path().join("wave8_prog");
    compile_c11_to_binary(&c_src, &bin).expect("compile c11");
    let mut cmd = Command::new(&bin);
    let out = run_cmd_retry(&mut cmd);
    assert!(
        out.status.success(),
        "C11 failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn assert_vm_c11_parity(source: &str) {
    let vm_out = run_vm(source);
    let c11_out = run_c11(source);
    assert_eq!(vm_out, c11_out, "VM vs C11 output diverged");
}

#[test]
fn task_7_2_path_and_fs_parity() {
    let dir_vm = tempdir().expect("vm tempdir");
    let dir_c11 = tempdir().expect("c11 tempdir");
    let make_src = |root: &str| {
        format!(
            "use `std/path`\n\
             use `std/fs`\n\
             let p = path.join(`a/b`, `c.tar.gz`)\n\
             print(p, path.dirname(p), path.basename(p), path.ext(p), path.stem(p))\n\
             print(path.normalize(`a/./b/../c`), path.is_abs(`/tmp`), path.is_abs(`rel`))\n\
             print(path.relative(`/a/b`, `/a/b/c/d`), path.with_ext(`a/b.txt`, `md`), path.sep())\n\
             print(path.split(`x/y/z`))\n\
             let sub = path.join(`{root}`, `sub/deep`)\n\
             let _ = fs.mkdir_all(sub)\n\
             let f1 = path.join(sub, `data.bin`)\n\
             let _ = fs.write_bytes(f1, [65, 66, 67, 68, 69, 70])\n\
             let _ = fs.flush(f1)\n\
             print(fs.seek(f1, 2, 3))\n\
             let f2 = path.join(sub, `link.bin`)\n\
             let _ = fs.hard_link(f1, f2)\n\
             let _ = fs.truncate(f2, 4)\n\
             print(fs.read_bytes(f1))\n\
             let _ = fs.remove_all(path.join(`{root}`, `sub`))\n\
             print(fs.exists(f1))"
        )
    };
    let vm_out = run_vm(&make_src(&dir_vm.path().to_string_lossy()));
    let c11_out = run_c11(&make_src(&dir_c11.path().to_string_lossy()));
    assert_eq!(vm_out, c11_out);
    assert!(vm_out.contains("[67, 68, 69]"));
    assert!(vm_out.contains("[65, 66, 67, 68]"));
}

#[test]
fn task_7_3_and_7_4_os_http_url_parity() {
    let src = "use `std/os`\n\
               use `std/http`\n\
               os.set_env(`PRPL_WAVE8_TEST`, `ok_val`)\n\
               print(os.env(`PRPL_WAVE8_TEST`))\n\
               os.unset_env(`PRPL_WAVE8_TEST`)\n\
               print(os.env(`PRPL_WAVE8_TEST`) == null)\n\
               print(os.platform(), os.arch(), os.cpu_count() >= 1, os.pid() > 0)\n\
               let u = http.url_parse(`https://example.com:8443/a/b?x=1&y=two%20three#sec`)\n\
               print(u.scheme, u.host, u.port, u.path, u.fragment)\n\
               print(http.url_resolve(`https://example.com/a/b`, `../c?k=v`))\n\
               print(http.url_decode(`hello+world%21%20%2F`))\n\
               let q = http.query_parse(`a=1&b=hello+world`)\n\
               print(q.a, q.b)";
    assert_vm_c11_parity(src);
}

#[test]
fn task_7_5_math_ieee754_parity() {
    let src = "use `std/math`\n\
               print(math.round(2.5), math.round(-2.5), math.fract(3.25))\n\
               print(math.sign(-4.0), math.sign(0.0), math.sign(9.0))\n\
               print(math.clamp(15.0, 0.0, 10.0), math.lerp(10.0, 20.0, 0.25))\n\
               print(math.min(3.5, -1.25), math.max(3.5, -1.25))\n\
               print(math.powi(2.0, 10), math.powi(2.0, -3), math.powi(5.0, 0))\n\
               print(math.gcd(48, 18), math.lcm(12, 18), math.fmod(7.5, 2.0))\n\
               print(math.is_finite(1.0), math.is_nan(math.sqrt(-1.0)), math.is_inf(math.exp(1000.0)))\n\
               print(math.round(math.to_degrees(math.to_radians(90.0))))\n\
               print(math.round(math.ln(math.e()) * 1000.0))";
    assert_vm_c11_parity(src);
}

#[test]
fn task_7_6_time_iso_crypto_ui_parity() {
    let src = "use `std/time`\n\
               use `std/iso`\n\
               use `std/crypto`\n\
               use `std/ui`\n\
               let d0 = time.parse_date(`2024-02-29`)\n\
               print(time.weekday(d0), time.day_of_year(d0))\n\
               print(time.is_leap_year(2024), time.is_leap_year(2023), time.is_leap_year(2000), time.is_leap_year(1900))\n\
               print(time.days_in_month(2024, 2), time.days_in_month(2023, 2), time.days_in_month(2024, 13))\n\
               print(time.format_date(time.add_months(d0, 1)), time.format_date(time.add_years(d0, 1)))\n\
               time.sleep_ms(1)\n\
               print(iso.mod97_compute(`271500`), iso.mod97_check(`98`))\n\
               print(iso.uuid_v5(`6ba7b810-9dad-11d1-80b4-00c04fd430c8`, `prpl.dev`))\n\
               print(iso.ip_canonical(`2001:0db8:0000:0000::0001`), iso.cidr_contains(`10.0.0.0/8`, `10.1.2.3`))\n\
               print(iso.semver_satisfies(`1.4.2`, `^1.2.0`), iso.semver_satisfies(`2.0.0`, `^1.2.0`))\n\
               print(crypto.blake3(`prpl-wave8`), crypto.sha512(`abc`))\n\
               print(ui.strip_ansi(ui.ansi_style(`hi`, `bold`)))";
    assert_vm_c11_parity(src);
}

#[test]
fn task_7_7_wave1_algorithmic_parity() {
    let src = "use `std/stats`\n\
               use `std/fixed`\n\
               use `std/search`\n\
               use `std/graph`\n\
               let w = stats.welford([2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0])\n\
               print(w.count, w.mean, w.variance, w.stddev)\n\
               print(stats.mahalanobis_diag([3.0, 5.0], [1.0, 2.0], [4.0, 9.0]))\n\
               print(stats.centered_cos_i8([10, 0], [0, 10], [5, 5]))\n\
               print(stats.centered_cos_i8([5, 5], [10, 0], [5, 5]))\n\
               let q1 = fixed.from_int(3)\n\
               let q2 = fixed.from_float(1.5)\n\
               print(fixed.to_int(fixed.mul(q1, q2)), fixed.to_float(fixed.div(q1, q2)))\n\
               print(fixed.add(q1, q2), fixed.sub(q1, q2), fixed.clamp(q1, 0, q2))\n\
               print(fixed.relu_norm_q16([-10, 100, 300]))\n\
               let h1 = search.min_heap_push([], 30)\n\
               let h2 = search.min_heap_push(h1, 10)\n\
               let h3 = search.min_heap_push(h2, 20)\n\
               let pop1 = search.min_heap_pop(h3)\n\
               print(pop1.value, pop1.heap)\n\
               print(search.topk([5, 1, 9, 3, 7, 2, 8], 3))\n\
               let mut g = graph.new()\n\
               g = graph.add_edge(g, [`a`, `b`], 1)\n\
               g = graph.add_edge(g, [`b`, `c`], 1)\n\
               g = graph.add_edge(g, [`c`, `a`], 1)\n\
               g = graph.add_edge(g, [`c`, `d`], 1)\n\
               g = graph.add_edge(g, [`d`, `e`], 1)\n\
               print(graph.scc(g))\n\
               print(graph.bidir_shortest_path(g, `a`, `e`))\n\
               print(graph.bidir_shortest_path(g, `a`, `z`))";
    assert_vm_c11_parity(src);
}

#[test]
fn task_7_8_probe_parity() {
    let src = "use `std/probe`\n\
               let s1 = probe.steps()\n\
               let s2 = probe.steps()\n\
               print(s2 > s1, probe.bytes() >= 0)";
    assert_vm_c11_parity(src);
}
