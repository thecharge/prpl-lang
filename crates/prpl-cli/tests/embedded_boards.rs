//! Exercise the public compiler with package-selected and local board definitions.
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn build(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_prpl"))
        .current_dir(dir)
        .args(["build", "--profile", "embedded", "main.prpl"])
        .args(args)
        .output()
        .unwrap()
}

fn expect_failure(out: &Output, needle: &str) {
    let reason = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "{reason}");
    assert!(reason.contains(needle), "{reason}");
    assert!(out.stdout.is_empty());
}

fn expect_object(dir: &Path, machine: u16) {
    let out = build(dir, &["-o", "board.o"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let bytes = fs::read(dir.join("board.o")).unwrap();
    assert_eq!(&bytes[..6], b"\x7fELF\x01\x01");
    assert_eq!(&bytes[18..20], &machine.to_le_bytes());
}

#[test]
fn inspect_all_presets_without_inferring_driver_or_hardware_results() {
    let boards = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../boards");
    for (file, tx, can, fd, serial, programmable) in [
        ("ch32v003_evt", 5, false, false, false, false),
        ("ch32v307_evt", 9, true, false, false, true),
        ("esp32c3_devkitm1", 21, true, false, true, false),
        ("esp32c6_devkitc1", 16, true, false, true, false),
        ("esp32c61_devkitc1_v2", 11, false, false, true, false),
        ("rp2040_pico", 0, false, false, false, true),
        ("stm32f4_nucleo", 2, true, false, false, true),
        ("stm32h7_nucleo", 56, true, true, false, true),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_prpl"))
            .args(["config", "--json", "--board"])
            .arg(boards.join(format!("{file}.toml")))
            .output()
            .unwrap();
        assert!(out.status.success(), "{file}: {out:?}");
        let data: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let silicon = &data["silicon"];
        assert_eq!(silicon.as_object().unwrap().len(), 12);
        assert_eq!(silicon["can"], can, "{file}");
        assert_eq!(silicon["can_fd"], fd, "{file}");
        assert_eq!(silicon["usb_serial_jtag"], serial, "{file}");
        assert_eq!(silicon["usb_device"], programmable, "{file}");
        assert_eq!(silicon["usb_host"], programmable, "{file}");
        assert_eq!(data["ports"]["uart0"]["signals"]["tx"], tx, "{file}");
        for field in ["driver", "compilation", "physical"] {
            assert_eq!(data[field], "unverified");
        }
    }
}

#[test]
fn board_reports_reject_conflicts_and_recover_with_fixed_signal_names() {
    let work = tempfile::tempdir().unwrap();
    let path = work.path().join("device.toml");
    let config = |flags: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_prpl"))
            .args(["config", "--board"])
            .arg(&path)
            .args(flags)
            .output()
            .unwrap()
    };
    expect_failure(&config(&[]), "device.toml");
    let preset = include_str!("../../../boards/esp32c6_devkitc1.toml");
    fs::write(&path, format!("{preset}\n[ports.serial]\nkind='usb_host'")).unwrap();
    expect_failure(&config(&[]), "usb_host");
    fs::write(
        &path,
        format!("{preset}\n[ports.serial]\nkind='usb_serial_jtag'"),
    )
    .unwrap();
    expect_failure(&config(&["--board", "other.toml"]), "--board");
    let out = config(&["--json"]);
    assert!(out.status.success(), "{out:?}");
    let data: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        data["ports"]["serial"]["signals"],
        serde_json::json!({"dm":12,"dp":13})
    );
    let report = config(&["--markdown"]);
    assert!(report.status.success());
    let table = String::from_utf8(report.stdout).unwrap();
    assert!(table.contains("| usb_serial_jtag | Supported | 1 | Unverified |"));
    assert!(table.contains("| usb_host | Unsupported | 0 |"));
}

#[test]
fn embedded_externs_reject_host_dependencies_and_accept_driver_hooks() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let declare = |name: &str| {
        fs::write(
            dir.join("main.prpl"),
            format!("@allow_unsafe(`adapter`)\n// @stack_bytes(64)\nextern fn {name}(n: int): int\nfn main(): int {{ return {name}(8) }}\n"),
        )
        .unwrap();
    };
    for symbol in [
        "malloc",
        "realloc",
        "free",
        "socket",
        "sendto",
        "pthread_create",
    ] {
        declare(symbol);
        let out = build(dir, &["--level", "3", "--emit-c"]);
        expect_failure(&out, &format!("hosted external '{symbol}'"));
    }
    declare("board_uart_tx");
    let out = build(
        dir,
        &["--level", "3", "--mcu", "esp32c61", "-o", "driver.o"],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn driver_requirement(dir: &Path, functions: &str) {
    let section = format!("[build]\nboard='device/board.toml'\n[build.drivers]\nuart0={functions}");
    let manifest = prpl_test_support::ManifestBuilder::new("console", "1.0.0")
        .level(3)
        .raw_section("[capabilities]\nffi = true")
        .supported_memory(&["tree", "fixed_slab"])
        .raw_section(&section)
        .build_toml();
    fs::write(dir.join(prpl_constants::MANIFEST_FILE), manifest).unwrap();
}

fn compile_adapter(dir: &Path, triple: &str, source: &str) {
    fs::write(dir.join("adapter.c"), source).unwrap();
    let result = Command::new("zig")
        .current_dir(dir)
        .args(["cc", "-target"])
        .args(triple.split_whitespace())
        .args(["-ffreestanding", "-c", "adapter.c", "-o", "device/uart.o"])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn require_real_driver_functions_before_emitting_board_code() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::create_dir(dir.join("device")).unwrap();
    let path = dir.join("device/board.toml");
    let preset = include_str!("../../../boards/rp2040_pico.toml");
    fs::write(&path, preset).unwrap();
    fs::write(dir.join("main.prpl"), "@allow_unsafe(`adapter`)\n// @stack_bytes(64)\nextern fn board_rx(): int\nfn main(): int { return board_rx() }\n").unwrap();
    let artifact = dir.join("board.o");
    fs::write(&artifact, b"prior").unwrap();
    driver_requirement(dir, "['board_rx']");
    expect_failure(&build(dir, &["--emit-c"]), "needs a driver object");
    fs::write(&path, format!("{preset}\n[drivers]\nunknown='uart.o'\n")).unwrap();
    expect_failure(&build(dir, &["--emit-c"]), "drivers.unknown");
    fs::write(&path, format!("{preset}\n[drivers]\nuart0='uart.o'\n")).unwrap();
    expect_failure(&build(dir, &["-o", "board.o"]), "Cannot read driver object");
    fs::write(dir.join("device/uart.o"), b"broken").unwrap();
    expect_failure(&build(dir, &["--emit-c"]), "relocatable ELF");
    let code = "long long board_rx(void) { return 12; }";
    compile_adapter(dir, "riscv32-freestanding-none", code);
    expect_failure(&build(dir, &["-o", "board.o"]), "rp2040");
    let arm = "thumb-freestanding-eabi -mcpu=cortex_m0plus";
    for bad in [
        "long long board_rx = 12;",
        "extern int board_rx(void); int other(void) { return board_rx(); }",
        "static int board_rx(void) { return 0; } int other(void) { return board_rx(); }",
    ] {
        compile_adapter(dir, arm, bad);
        expect_failure(&build(dir, &["--emit-c"]), "does not define");
    }
    compile_adapter(dir, arm, code);
    for bad in ["[]", "['other']", "['board_rx','board_rx']"] {
        driver_requirement(dir, bad);
        expect_failure(&build(dir, &["--emit-c"]), "distinct extern functions");
    }
    driver_requirement(dir, "['board_rx']");
    compile_adapter(dir, arm, &format!("char ring[270336]; {code}"));
    expect_failure(&build(dir, &["-o", "board.o"]), "stack exceed 270336");
    assert_eq!(fs::read(artifact).unwrap(), b"prior");
    compile_adapter(dir, arm, code);
    assert!(build(dir, &["--emit-c"]).status.success());
    expect_object(dir, 40);
    check_relocated_driver(dir);
    fs::write(
        &path,
        format!(
            "{}\n[drivers]\nuart0='uart.o'\n",
            include_str!("../../../boards/esp32c6_devkitc1.toml")
        ),
    )
    .unwrap();
    expect_failure(&build(dir, &["--emit-c"]), "riscv32");
    compile_adapter(dir, "riscv32-freestanding-none", code);
    expect_failure(&build(dir, &["--emit-c"]), "compatible ABI");
    compile_adapter(
        dir,
        "riscv32-freestanding-none -mcpu=generic_rv32+e+c -mabi=ilp32e",
        code,
    );
    expect_failure(&build(dir, &["--emit-c"]), "compatible ABI");
    compile_adapter(
        dir,
        "riscv32-freestanding-none -mcpu=generic_rv32+m+a+c",
        code,
    );
    expect_object(dir, 243);
    check_relocated_driver(dir);
}

fn check_relocated_driver(dir: &Path) {
    use object::read::elf::ElfFile32;
    use object::{Object, ObjectSymbol};
    let result = Command::new("zig")
        .current_dir(dir)
        .args([
            "ld.lld",
            "-r",
            "board.o",
            "device/uart.o",
            "-o",
            "combined.o",
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    for (name, defined) in [("board.o", false), ("combined.o", true)] {
        let data = fs::read(dir.join(name)).unwrap();
        let file = ElfFile32::<object::Endianness>::parse(data.as_slice()).unwrap();
        let symbol = file.symbols().find(|s| s.name() == Ok("board_rx")).unwrap();
        assert_eq!(symbol.is_definition(), defined);
    }
}

#[test]
fn check_input_sections_before_replacing_board_outputs() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let board = dir.join("board.toml");
    let preset = include_str!("../../../boards/ch32v003_evt.toml");
    fs::write(&board, preset).unwrap();
    fs::write(dir.join("main.prpl"), "fn main() { print(42) }\n").unwrap();
    expect_object(dir, 243);
    let target = dir.join("board.o");
    let header = target.with_extension("h");
    let previous = fs::read(&target).unwrap();
    let text = fs::read_to_string(&header).unwrap();
    let bound = |name| {
        text.lines()
            .find(|line| line.starts_with(name))
            .unwrap()
            .split_whitespace()
            .last()
            .unwrap()
            .parse::<u64>()
            .unwrap()
    };
    assert_eq!(bound("#define PRPL_BOARD_STACK_BYTES"), 768);
    let ram = bound("#define PRPL_OBJECT_STATIC_BYTES") + 768;
    let flash = bound("#define PRPL_OBJECT_LOAD_BYTES");
    for (invalid, needle) in [
        (
            preset.replace("2_048", &(ram - 1).to_string()),
            "stack exceed",
        ),
        (
            preset.replace("16_384", &(flash - 1).to_string()),
            "bytes of flash",
        ),
        (preset.replace("768", "2048"), "stack_bytes"),
        (preset.replace("768", "0"), "stack_bytes"),
    ] {
        fs::write(&board, invalid).unwrap();
        expect_failure(&build(dir, &["-o", "board.o"]), needle);
        assert_eq!(fs::read(&target).unwrap(), previous);
        assert_eq!(fs::read_to_string(&header).unwrap(), text);
    }
    let exact = preset
        .replace("2_048", &ram.to_string())
        .replace("16_384", &flash.to_string());
    fs::write(&board, exact).unwrap();
    expect_object(dir, 243);
}

#[test]
fn requires_a_writable_distinct_driver_header() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(dir.join("main.prpl"), "fn main() { print(42) }\n").unwrap();
    let header = dir.join("board.h");
    fs::create_dir(&header).unwrap();
    let args = ["--mcu", "esp32c61", "-o", "board.o"];
    expect_failure(&build(dir, &args), "cannot write embedded header 'board.h'");
    fs::remove_dir(&header).unwrap();
    assert!(build(dir, &args).status.success());
    let content = fs::read_to_string(&header).unwrap();
    assert!(content.contains("prpl_irq_dispatch"));
    let collision = build(dir, &["--mcu", "esp32c61", "-o", "board.h"]);
    expect_failure(&collision, "object and header would share");
    assert_eq!(fs::read_to_string(header).unwrap(), content);
}

#[test]
fn selects_local_and_package_boards_and_checks_overrides() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(dir.join("main.prpl"), "fn main() { print(42) }\n").unwrap();
    fs::write(
        dir.join("board.toml"),
        include_str!("../../../boards/rp2040_pico.toml"),
    )
    .unwrap();
    expect_object(dir, 40);
    expect_failure(&build(dir, &["--mcu", "stm32g0", "--emit-c"]), "rp2040");
    assert!(
        build(dir, &["--arch", "thumbv6m", "--emit-c"])
            .status
            .success()
    );
    let manifest = prpl_test_support::ManifestBuilder::new("device", "1.0.0")
        .supported_memory(&["tree", "fixed_slab"])
        .raw_section("[build]\nboard='custom.toml'")
        .build_toml();
    fs::write(dir.join(prpl_constants::MANIFEST_FILE), manifest).unwrap();
    expect_failure(&build(dir, &["--emit-c"]), "custom.toml");
    fs::write(
        dir.join("custom.toml"),
        include_str!("../../../boards/esp32c61_devkitc1_v2.toml"),
    )
    .unwrap();
    expect_failure(&build(dir, &["--mcu", "esp32c6", "--emit-c"]), "esp32c61");
    expect_failure(
        &build(dir, &["--arch", "cortex-m4", "--emit-c"]),
        "esp32c61",
    );
    expect_failure(&build(dir, &["--slab-bytes", "327680", "--emit-c"]), "RAM");
    expect_failure(
        &build(dir, &["--slab-bytes", "bad", "--emit-c"]),
        "--slab-bytes",
    );
    let out = build(
        dir,
        &["--mcu", "esp32-c61", "--slab-bytes", "2048", "--emit-c"],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("PRPL_EMBEDDED_SLAB_BYTES 2048u"));
    expect_object(dir, 243);
}

#[test]
fn embedded_build_rejects_unsupported_controller_before_emission() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(dir.join("main.prpl"), "fn main() { print(42) }\n").unwrap();
    let board = include_str!("../../../boards/esp32c6_devkitc1.toml");
    let file = dir.join("board.toml");
    fs::write(&file, format!("{board}\n[ports.bus]\nkind='usb_host'")).unwrap();
    expect_failure(&build(dir, &["--emit-c"]), "usb_host");
    fs::write(
        file,
        format!("{board}\n[ports.bus]\nkind='usb_serial_jtag'"),
    )
    .unwrap();
    assert!(build(dir, &["--emit-c"]).status.success());
}

fn example(name: &str, args: &[&str]) -> Vec<u8> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/embedded_mcu")
        .join(name)
        .join("main.prpl");
    let out = Command::new(env!("CARGO_BIN_EXE_prpl"))
        .args(args)
        .arg(source)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

#[test]
fn bus_inspector_agrees_across_vm_native_and_repeated_embedded_runs() {
    const EXPECTED: &[u8] = b"CAN FD id=291 dlc=9 valid=true accepted=true\nUSB request=6 value=256 length=18\nUSB endpoint offset=9 address=129\n";
    check_replay("bus_inspector", EXPECTED);
}

#[test]
fn queued_frames_survive_loop_rewinds_and_restarts() {
    check_replay(
        "peripheral_loop",
        b"CAN RX full at 1040 us\nCAN TX accepted=true time=1000 us overruns=1\nUSB address=0->37 read=18 reset=0\n",
    );
}

#[test]
fn register_probe_survives_nested_callbacks_and_restarts() {
    check_replay(
        "register_probe",
        b"I2C refused=true sample=300\nSPI header=62,20 device=1 revision=2 matched=true\n",
    );
    check_objects("register_probe");
}

#[test]
fn serial_capture_separates_overwritten_frames_and_restarts_spi_selection() {
    check_replay(
        "serial_capture",
        b"UART lost=2 discarded=2 idle=true sample=7\nSPI short=1 reply=130,7 received=1,0\n",
    );
    check_objects("serial_capture");
}

#[test]
fn usb_composite_rejects_duplicate_endpoint_before_routing() {
    check_replay(
        "usb_composite",
        b"USB conflict rejected=true interfaces=2\ncommands OUT=1 IN=129 interface=0\nevents IN=130 interface=1 interval=10ms\n",
    );
    check_objects("usb_composite");
}

#[test]
fn hid_input_retries_after_busy_and_uses_report_id() {
    check_replay(
        "hid_input",
        b"HID id=7 idle=8ms first=true quiet=false\nbusy=true retry=true value=43\n",
    );
    check_objects("hid_input");
}

#[test]
fn signal_loop_calibrates_adc_and_recovers_pwm_after_wrap() {
    check_replay(
        "signal_loop",
        b"ADC raw=1024 microvolts=819200\nPWM period=1000 high=256 low=744 ticks\n",
    );
    check_objects("signal_loop");
}

#[test]
fn freestanding_queue_requires_no_host_atomic_helpers() {
    check_objects("peripheral_loop");
}

fn replay_budget(name: &str) -> &'static str {
    match name {
        "serial_capture" | "usb_composite" => "16384",
        _ => "32768",
    }
}

fn check_objects(name: &str) {
    let temp = tempfile::tempdir().unwrap();
    for (mcu, machine) in [("rp2040", 40_u16), ("esp32c61", 243)] {
        let object = temp.path().join(format!("{mcu}.o"));
        example(
            name,
            &[
                "build",
                "--mcu",
                mcu,
                "--slab-bytes",
                replay_budget(name),
                "-o",
                object.to_str().unwrap(),
            ],
        );
        let bytes = fs::read(object).unwrap();
        assert_eq!(&bytes[18..20], &machine.to_le_bytes());
    }
}

fn check_replay(name: &str, expected: &[u8]) {
    assert_eq!(example(name, &["run", "--vm"]), expected);
    assert_eq!(example(name, &["run"]), expected);
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let emitted = example(
        name,
        &[
            "build",
            "--mcu",
            "esp32c61",
            "--slab-bytes",
            replay_budget(name),
            "--emit-c",
        ],
    );
    fs::write(dir.join("program.c"), emitted).unwrap();
    fs::write(dir.join("embedded.h"), prpl_backend_c11::EMBEDDED_C_HEADER).unwrap();
    fs::write(
        dir.join("host.c"),
        r#"#include "embedded.h"
#include <stdio.h>
int main(void) {
    size_t used = 0;
    for (unsigned i = 0; i < 3; ++i) {
        if (prpl_embedded_run() != 0 || prpl_emb_stderr_len() != 0) return 1;
        if (i && used != prpl_slab_used_bytes()) return 2;
        used = prpl_slab_used_bytes();
        if (used > prpl_slab_cap_bytes()) return 3;
        fwrite(prpl_emb_stdout_ptr(), 1, prpl_emb_stdout_len(), stdout);
    }
    return 0;
}
"#,
    )
    .unwrap();
    let bin = dir.join("repeat");
    let cc = prpl_backend::toolchain::command("zig")
        .unwrap()
        .current_dir(dir)
        .args(["cc", "-std=c11", "program.c", "host.c", "-o"])
        .arg(&bin)
        .output()
        .unwrap();
    assert!(
        cc.status.success(),
        "{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let out = Command::new(bin).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(out.stdout, expected.repeat(3));
}
