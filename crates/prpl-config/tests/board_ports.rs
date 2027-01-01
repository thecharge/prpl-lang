//! Public board format tests. The fixtures describe controller classes, not physical routing.
use prpl_config::board::BoardDefinition;

fn parse(mcu: &str, port: &str) -> Result<BoardDefinition, String> {
    let arch = if mcu.starts_with("stm") || mcu == "rp2040" {
        "arm-cortex-m"
    } else {
        "riscv32"
    };
    BoardDefinition::parse(&format!(
        r#"
[board]
name = "fixture"
mcu = "{mcu}"
arch = "{arch}"
clock_hz = 1000000
ram_bytes = 2048
flash_bytes = 16384

[ports.bus]
{port}
"#
    ))
    .map_err(|e| e.to_string())
}

#[test]
fn rejects_unknown_and_cross_wired_ports() {
    for bad in [
        "kind='invented'",
        "kind='spi'\nsda=1\nscl=2",
        "kind='uart'\ntx=0\nrx=1\nbaud=0",
        "kind='i2c'\nsda=2",
        "kind='i2c'\nsda=2\nscl=3\nbaud=100",
        "kind='can'\ntx=4\nrx=4\nbitrate=500000",
        "kind='can'\ntx=1\nrx=2\nbitrate=500000\ndata_bitrate=2000000",
    ] {
        let err = parse("stm32h7", bad).unwrap_err();
        assert!(err.contains("bus"), "{bad} gave {err}");
    }
}

#[test]
fn native_controller_matrix_is_explicit() {
    for (mcu, classic, fd, serial, programmable) in [
        ("esp32c3", true, false, true, false),
        ("esp32c6", true, false, true, false),
        ("esp32c61", false, false, true, false),
        ("rp2040", false, false, false, true),
        ("stm32f4", true, false, false, true),
        ("stm32h7", true, true, false, true),
        ("ch32v003", false, false, false, false),
        ("ch32v307", true, false, false, true),
    ] {
        for (port, supported) in [
            ("kind='can'\ntx=1\nrx=2\nbitrate=500000", classic),
            (
                "kind='can_fd'\ntx=1\nrx=2\nbitrate=500000\ndata_bitrate=2000000",
                fd,
            ),
            ("kind='usb_serial_jtag'", serial),
            ("kind='usb_device'", programmable),
            ("kind='usb_host'", programmable),
        ] {
            let result = parse(mcu, port);
            assert_eq!(result.is_ok(), supported, "{mcu} {port} {result:?}");
        }
    }
}

#[test]
fn summaries_include_bus_rates_and_signal_owners() {
    let def = parse(
        "stm32h7",
        "kind='can_fd'\ntx=1\nrx=2\nbitrate=500000\ndata_bitrate=2000000",
    )
    .unwrap();
    let hover = def.hover_markdown("bus").unwrap();
    for token in ["tx=GPIO1", "rx=GPIO2", "500000", "2000000"] {
        assert!(hover.contains(token), "{hover}");
    }
    let uart = parse("esp32c61", "kind='rs485'\ntx=1\nrx=2\nde=3\nbaud=9600").unwrap();
    assert!(uart.ports["bus"].summary().contains("de=GPIO3"));
}

#[test]
fn pin_modes_architecture_and_board_namespace_are_checked() {
    let source = include_str!("../../../boards/esp32c6_devkitc1.toml");
    for (old, new, detail) in [
        ("riscv32", "arm-cortex-m", "architecture"),
        ("input_pullup", "typo", "button"),
        ("ports.uart0", "ports.led", "both a pin and a port"),
        ("tx = 16", "tx = 8", "GPIO8"),
    ] {
        let error = BoardDefinition::parse(&source.replace(old, new)).unwrap_err();
        assert!(error.to_string().contains(detail), "{error}");
    }
    assert!(BoardDefinition::parse(source).is_ok());
}

#[test]
fn c61_memory_bus_and_boot_straps_reject_pin_and_port_claims() {
    let profile = include_str!("../../../boards/esp32c61_devkitc1_v2.toml");
    for pin in (7..=9).chain(14..=21) {
        let route = profile.replace("tx = 11", &format!("tx = {pin}"));
        let direct = format!("{profile}\n[pins.aux]\nmode='input'\npin={pin}\n");
        for (src, owner) in [(route, "board.uart0.tx"), (direct, "board.aux")] {
            let message = BoardDefinition::parse(&src).unwrap_err().to_string();
            assert!(
                message.contains(owner) && message.contains(&format!("GPIO{pin}")),
                "{message}"
            );
            assert!(message.contains(if pin < 10 { "strapping" } else { "memory" }));
        }
    }
    let wrong = profile.replace("mcu = \"esp32c61\"", "mcu = \"esp32c6\"");
    assert!(
        BoardDefinition::parse(&wrong)
            .unwrap_err()
            .to_string()
            .contains("esp32c61")
    );
    assert!(BoardDefinition::parse(profile).is_ok());
    assert!(parse("esp32c61", "kind='uart'\ntx=14\nrx=5\nbaud=9600").is_ok());
}

#[test]
fn pico_usb_roles_require_exclusive_controller_ownership() {
    for role in ["usb_host", "usb_device"] {
        let both = format!("kind='usb_device'\n[ports.other]\nkind='{role}'");
        let err = parse("rp2040", &both).unwrap_err();
        assert!(
            err.contains("board.bus") && err.contains("board.other"),
            "{err}"
        );
        assert!(parse("rp2040", &format!("kind='{role}'")).is_ok());
    }
}

#[test]
fn fixed_serial_usb_claims_both_data_pins() {
    for (mcu, dm) in [("esp32c3", 18), ("esp32c6", 12), ("esp32c61", 12)] {
        for pin in [dm, dm + 1] {
            let config = format!("kind='usb_serial_jtag'\n[pins.led]\nmode='output'\npin={pin}");
            let err = parse(mcu, &config).unwrap_err();
            assert!(
                err.contains("board.led") && err.contains("board.bus."),
                "{err}"
            );
        }
    }
}

#[test]
fn board_errors_stop_discovery_and_recover_after_repair() {
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("child");
    std::fs::create_dir(&sub).unwrap();
    let board = include_str!("../../../boards/rp2040_pico.toml");
    std::fs::write(dir.path().join("board.toml"), board).unwrap();
    std::fs::write(sub.join("board.toml"), board).unwrap();
    std::fs::write(sub.join("pkg.toml"), "[build]\nboard='required.toml'").unwrap();
    for invalid in [None, Some("bad toml")] {
        if let Some(raw) = invalid {
            std::fs::write(sub.join("required.toml"), raw).unwrap();
        }
        let err = BoardDefinition::resolve_for_file(&sub).unwrap_err();
        assert!(err.to_string().contains("required.toml"));
        assert!(BoardDefinition::discover_for_file(&sub).is_none());
    }
    std::fs::write(sub.join("required.toml"), board).unwrap();
    assert_eq!(
        BoardDefinition::discover_for_file(&sub).unwrap().0,
        sub.join("required.toml")
    );
}

fn collect_toml_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .expect("read boards dir")
        .map(|e| e.expect("dir entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_toml_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("toml") {
            out.push(path);
        }
    }
}

#[test]
fn all_shipped_boards_parse_and_round_trip() {
    let boards_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../boards");
    let mut files = Vec::new();
    collect_toml_files(&boards_dir, &mut files);
    assert!(
        files.len() >= 14,
        "expected at least 14 shipped boards, found {}",
        files.len()
    );
    for file in files {
        let raw = std::fs::read_to_string(&file).expect("read board file");
        let parsed = BoardDefinition::parse(&raw)
            .unwrap_or_else(|e| panic!("failed to parse {}: {e}", file.display()));
        let serialized = toml::to_string(&parsed)
            .unwrap_or_else(|e| panic!("failed to serialize {}: {e}", file.display()));
        let reparsed = BoardDefinition::parse(&serialized)
            .unwrap_or_else(|e| panic!("failed to reparse {}: {e}", file.display()));
        assert_eq!(
            parsed,
            reparsed,
            "round-trip mismatch for {}",
            file.display()
        );
    }
}

#[test]
fn vendor_memory_mmio_and_sim_sections_validate_bounds() {
    let stm32 = include_str!("../../../boards/st/stm32f4.toml");
    let def = BoardDefinition::parse(stm32).expect("stm32f4 vendor board");
    assert_eq!(def.memory.as_ref().unwrap().slab_bytes, 32_768);
    assert_eq!(def.mmio["gpioa"].access, "rw");
    assert_eq!(def.sim.as_ref().unwrap().runner, "qemu");

    let bad_slab = stm32.replace("slab_bytes = 32_768", "slab_bytes = 200_000");
    assert!(
        BoardDefinition::parse(&bad_slab)
            .unwrap_err()
            .to_string()
            .contains("slab_bytes")
    );

    let bad_access = stm32.replace("access = \"rw\"", "access = \"exec\"");
    assert!(
        BoardDefinition::parse(&bad_access)
            .unwrap_err()
            .to_string()
            .contains("access mode")
    );

    let bad_sim = stm32.replace("runner = \"qemu\"", "runner = \"\"");
    assert!(
        BoardDefinition::parse(&bad_sim)
            .unwrap_err()
            .to_string()
            .contains("[sim]")
    );
}
