#![forbid(unsafe_code)]
//! Targeted tests for `prpl-config` CMSIS-SVD importer (`svd.rs`) and README/skill templates (`readme.rs`).

use prpl_config::readme::{
    AgentLoopOutputs, agent_authoring_skill, agent_verify_loop_skill, render_domain_skill,
    stdlib_skill,
};
use prpl_config::svd::import_svd_xml;

fn minimal_svd(name: &str, cpu: &str, peripherals: &str) -> String {
    format!("<device><name>{name}</name><cpu>{cpu}</cpu>{peripherals}</device>")
}

#[test]
fn readme_skill_renderers_substitute_all_inputs() {
    let stdlib = stdlib_skill(42, "- `std/io`\n");
    assert!(stdlib.contains("42"));
    assert!(stdlib.contains("std/io"));

    assert_eq!(render_domain_skill("domain-body"), "domain-body");

    let outputs = AgentLoopOutputs {
        sig: "SIG_OUT\n",
        fmt: "FMT_OUT\n",
        check: "CHECK_OUT\n",
        test: "TEST_OUT\n",
        prove: "PROVE_OUT\n",
        sec: "SEC_OUT\n",
    };
    let auth = agent_authoring_skill(&outputs);
    assert!(auth.contains("SIG_OUT"));

    let verify = agent_verify_loop_skill(&outputs);
    for needle in ["FMT_OUT", "CHECK_OUT", "TEST_OUT", "PROVE_OUT", "SEC_OUT"] {
        assert!(verify.contains(needle), "missing {needle}");
    }
}

#[test]
fn svd_rejects_missing_root_name_or_malformed_peripherals() {
    assert!(import_svd_xml("<name>X</name></device>").is_err());
    assert!(import_svd_xml("<device><name>X</name>").is_err());
    assert!(import_svd_xml("<device><name></name></device>").is_err());
    assert!(import_svd_xml("<device><name>unclosed</device>").is_err());
    assert!(import_svd_xml("<device><name>X</name><peripheral").is_err());
    assert!(import_svd_xml("<device><name>X</name><peripheral><name>U</name></device>").is_err());

    let zero_base = minimal_svd(
        "STM32F4",
        "",
        "<peripheral><name>UART0</name><baseAddress>0x0</baseAddress></peripheral>",
    );
    assert!(import_svd_xml(&zero_base).is_err());

    let unaligned = minimal_svd(
        "STM32F4",
        "",
        "<peripheral><name>UART0</name><baseAddress>0x40000002</baseAddress></peripheral>",
    );
    assert!(import_svd_xml(&unaligned).is_err());
}

#[test]
fn svd_infers_all_silicon_families_and_clock_and_size_fallbacks() {
    let cases = [
        ("RP2350", "", "rp2350", "arm-cortex-m", 150_000_000),
        ("RP2040", "", "rp2040", "arm-cortex-m", 133_000_000),
        (
            "GENERIC_A",
            "<name>CM0+</name>",
            "rp2040",
            "arm-cortex-m",
            133_000_000,
        ),
        ("NRF52840", "", "nrf52840", "arm-cortex-m", 64_000_000),
        ("STM32H743", "", "stm32h7", "arm-cortex-m", 480_000_000),
        (
            "GENERIC_B",
            "<name>CM7</name>",
            "stm32h7",
            "arm-cortex-m",
            480_000_000,
        ),
        ("CH32V003", "", "ch32v003", "riscv32", 48_000_000),
        ("ESP32C6", "", "esp32c6", "riscv32", 160_000_000),
        ("ESP32-C6", "", "esp32c6", "riscv32", 160_000_000),
        ("ESP32C3", "", "esp32c3", "riscv32", 160_000_000),
        ("ESP32-C3", "", "esp32c3", "riscv32", 160_000_000),
        (
            "GENERIC_C",
            "<name>RV32IMAC</name>",
            "esp32c3",
            "riscv32",
            160_000_000,
        ),
        ("STM32F407", "", "stm32f4", "arm-cortex-m", 168_000_000),
    ];
    for (dev, cpu, want_mcu, want_arch, want_clk) in cases {
        let res = import_svd_xml(&minimal_svd(dev, cpu, "")).expect(dev);
        assert_eq!(res.board.board.mcu, want_mcu, "dev={dev}");
        assert_eq!(res.board.board.arch, want_arch, "dev={dev}");
        assert_eq!(res.board.board.clock_hz, want_clk, "dev={dev}");
    }

    // Zero clock falls back to default; positive clock overrides.
    let zero_clk = import_svd_xml(&minimal_svd("STM32F4", "<clock>0</clock>", "")).unwrap();
    assert_eq!(zero_clk.board.board.clock_hz, 168_000_000);
    let custom_clk =
        import_svd_xml(&minimal_svd("STM32F4", "<clock>72000000</clock>", "")).unwrap();
    assert_eq!(custom_clk.board.board.clock_hz, 72_000_000);

    // Zero size falls back to 0x400; uppercase 0X hex parses cleanly.
    let periphs = "\
<peripheral><name>GPIOA</name><baseAddress>0x40000000</baseAddress><size>0</size></peripheral>\
<peripheral><name>GPIOB</name><baseAddress>0x40001000</baseAddress><size>0X200</size></peripheral>";
    let res = import_svd_xml(&minimal_svd("STM32F4", "", periphs)).unwrap();
    assert_eq!(res.peripherals.len(), 2);
    assert_eq!(res.peripherals[0].size, 0x400);
    assert_eq!(res.peripherals[1].size, 0x200);
    assert!(res.toml.contains("\n[board]\n"));
}

#[test]
fn svd_synthesizes_ports_with_pin_allocation_and_sanitizes_names() {
    // SPI first (4 pins: 0..3), then I2C (2 pins: 4..5), then USART (2 pins: 6..7),
    // plus duplicates and suffix-only names that must NOT synthesize ports.
    let periphs = "\
<peripheral><name>my_spi</name><baseAddress>0x40000000</baseAddress></peripheral>\
<peripheral><name>my_i2c</name><baseAddress>0x40000400</baseAddress></peripheral>\
<peripheral><name>my_uart</name><baseAddress>0x40000800</baseAddress></peripheral>\
<peripheral><name>spi1</name><baseAddress>0x40001000</baseAddress></peripheral>\
<peripheral><name>spi2</name><baseAddress>0x40001400</baseAddress></peripheral>\
<peripheral><name>i2c1</name><baseAddress>0x40002000</baseAddress></peripheral>\
<peripheral><name>i2c2</name><baseAddress>0x40002400</baseAddress></peripheral>\
<peripheral><name>usart1</name><baseAddress>0x40003000</baseAddress></peripheral>\
<peripheral><name>uart2</name><baseAddress>0x40003400</baseAddress></peripheral>";
    let res = import_svd_xml(&minimal_svd("STM32__F4!!", "", periphs)).unwrap();
    assert_eq!(res.board.board.name, "stm32-f4");
    assert_eq!(res.board.ports.len(), 3);

    let spi = &res.board.ports["spi0"];
    assert_eq!(
        (spi.sck, spi.mosi, spi.miso, spi.cs),
        (Some(0), Some(1), Some(2), Some(3))
    );
    assert!(spi.description.as_deref().unwrap().contains("spi1"));

    let i2c = &res.board.ports["i2c0"];
    assert_eq!((i2c.sda, i2c.scl), (Some(4), Some(5)));
    assert!(i2c.description.as_deref().unwrap().contains("i2c1"));

    let uart = &res.board.ports["uart0"];
    assert_eq!(
        (uart.tx, uart.rx, uart.baud),
        (Some(6), Some(7), Some(115_200))
    );
    assert!(uart.description.as_deref().unwrap().contains("usart1"));

    // UART prefix alone (without USART) also synthesizes uart0.
    let uart_only = import_svd_xml(&minimal_svd(
        "---",
        "",
        "<peripheral><name>uart0</name><baseAddress>0x40004000</baseAddress></peripheral>",
    ))
    .unwrap();
    assert_eq!(uart_only.board.board.name, "imported-board");
    assert!(uart_only.board.ports.contains_key("uart0"));
}
