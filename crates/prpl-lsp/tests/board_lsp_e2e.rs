//! End-to-end tests for external MCU board TOML definitions (`boards/*.toml`),
//! compile-time GPIO pin-conflict rejection, and `prpl-lsp` `board.*` completions & hover.

use prpl_config::board::BoardDefinition;
use prpl_lsp::complete::build_completions_at;
use prpl_lsp::features::build_hover;
use std::collections::BTreeMap;
use std::path::Path;

#[test]
fn all_seven_shipped_mcu_board_tomls_parse_and_validate_cleanly() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let boards = [
        "boards/esp32c3_devkitm1.toml",
        "boards/esp32c6_devkitc1.toml",
        "boards/stm32f4_nucleo.toml",
        "boards/stm32h7_nucleo.toml",
        "boards/rp2040_pico.toml",
        "boards/ch32v003_evt.toml",
        "boards/ch32v307_evt.toml",
    ];
    for rel in boards {
        let raw =
            std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"));
        let def =
            BoardDefinition::parse(&raw).unwrap_or_else(|e| panic!("parse/validate {rel}: {e}"));
        assert!(def.pins.contains_key("led"), "{rel} missing led pin");
        assert!(def.ports.contains_key("uart0"), "{rel} missing uart0 port");
    }
}

#[test]
fn board_definition_rejects_gpio_pin_conflicts() {
    let conflicting = r#"
[board]
name = "bad-board"
mcu = "esp32c3"
arch = "riscv32"
clock_hz = 160000000
ram_bytes = 409600
flash_bytes = 4194304

[pins]
led = { pin = 8, mode = "output" }

[ports.uart0]
kind = "uart"
tx = 8
rx = 20
baud = 115200
"#;
    let err = BoardDefinition::parse(conflicting)
        .expect_err("expected pin conflict error")
        .to_string();
    assert!(
        err.contains("GPIO8 pin conflict"),
        "expected GPIO8 conflict message, got: {err}"
    );
}

#[test]
fn lsp_completes_and_hovers_selected_board_pins_and_ports() {
    let dir = tempfile::tempdir().expect("tempdir");
    let board_path = dir.path().join("board.toml");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let esp_toml =
        std::fs::read_to_string(root.join("boards/esp32c3_devkitm1.toml")).expect("read esp32c3");
    std::fs::write(&board_path, esp_toml).expect("write board toml");
    let src_path = dir.path().join("main.prpl");
    let src = "fn main() {\n    let x = board.\n}\n";
    std::fs::write(&src_path, src).expect("write main.prpl");

    let uri = format!("file://{}", src_path.display());
    let mut docs = BTreeMap::new();
    docs.insert(uri.clone(), src.to_owned());

    let items = build_completions_at(&docs, &uri, 1, 18);
    let labels: Vec<&str> = items
        .iter()
        .filter_map(|v| v.get("label").and_then(|l| l.as_str()))
        .collect();
    assert!(labels.contains(&"led"), "expected led in {labels:?}");
    assert!(labels.contains(&"uart0"), "expected uart0 in {labels:?}");
    assert!(labels.contains(&"i2c0"), "expected i2c0 in {labels:?}");

    let hover = build_hover("uart0", &docs, &[]).expect("expected uart0 hover");
    let md = hover["contents"]["value"].as_str().unwrap_or("");
    assert!(md.contains("UART"), "expected UART in hover: {md}");
    assert!(md.contains("GPIO21"), "expected tx GPIO21 in hover: {md}");
    assert!(
        md.contains("esp32c3-devkitm-1"),
        "expected board name in hover: {md}"
    );
}

#[test]
fn board_bus_completion_and_hover_show_controller_details() {
    let dir = tempfile::tempdir().unwrap();
    let board = format!(
        "{}\n[ports.can0]\nkind='can_fd'\ntx=50\nrx=51\nbitrate=500000\ndata_bitrate=2000000\n[ports.usb0]\nkind='usb_device'\n",
        include_str!("../../../boards/stm32h7_nucleo.toml")
    );
    std::fs::write(dir.path().join("board.toml"), board).unwrap();
    let uri = format!("file://{}", dir.path().join("main.prpl").display());
    let docs = BTreeMap::from([(
        uri.clone(),
        "fn main() {\n    let x = board.\n}\n".to_owned(),
    )]);
    let items = build_completions_at(&docs, &uri, 1, 18);
    for (name, detail) in [("can0", "2000000 bit/s"), ("usb0", "USB_DEVICE")] {
        let item = items.iter().find(|it| it["label"] == name).unwrap();
        assert!(item["detail"].as_str().unwrap().contains(detail));
        let card = build_hover(name, &docs, &[]).unwrap();
        assert!(card["contents"]["value"].as_str().unwrap().contains(detail));
    }
}
