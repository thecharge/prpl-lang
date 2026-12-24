"""Inspect the offline ESP-IDF products. No connection to a serial device."""
import hashlib
import json
import re
import subprocess

from board import MODULE, SDK, TARGET, digest, require

BOOT = "bootloader/bootloader.bin"
TABLE = "partition_table/partition-table.bin"
APP = "prpl_console.bin"
LAYOUT = {"0x0": BOOT, "0x8000": TABLE, "0x10000": APP}
FACTORY_BYTES = 1 << 20


def output(*args):
    return subprocess.check_output(args, timeout=60, text=True)


def check_layout(settings, sizes):
    require(settings["extra_esptool_args"]["chip"] == TARGET["chip"], "Wrong flash target")
    require(settings["flash_files"] == LAYOUT, "Unexpected flash offsets or files")
    require(settings["flash_settings"] == dict(flash_mode="dio", flash_freq="80m", flash_size="8MB"),
            "Unexpected flash mode or size")
    for path, limit in ((BOOT, 0x8000), (TABLE, 0x1000), (APP, FACTORY_BYTES)):
        require(0 < sizes[path] <= limit, f"Empty or oversized {path}")
    end = int(settings["app"]["offset"], 16) + FACTORY_BYTES
    require(end == 0x110000 and end <= MODULE["flash"], "Factory app outside flash")


def check_partitions(sdk, table):
    decoded = output("python", sdk / "components/partition_table/gen_esp32part.py", table)
    rows = [s for s in decoded.splitlines() if s and not s.startswith("#")]
    require(rows == ["nvs,data,nvs,0x9000,24K,", "phy_init,data,phy,0xf000,4K,",
                     "factory,app,factory,0x10000,1M,"], "Wrong partition table")


def header(data):
    require(len(data) >= 56 and data[0] == 0xE9, "Invalid ESP image header")
    require(int.from_bytes(data[12:14], "little") == TARGET["chip_id"],
            "Image is not for ESP32-C61")
    lo = int.from_bytes(data[15:17], "little")
    hi = int.from_bytes(data[17:19], "little")
    require(lo <= TARGET["revision"] <= hi, "Image cannot run on the fitted chip revision")
    require(data[23] == 1 and hashlib.sha256(data[:-32]).digest() == data[-32:],
            "Wrong appended image digest")
    return int.from_bytes(data[4:8], "little")


RADIO_COMPONENTS = frozenset({"esp_wifi", "esp_phy", "esp_coex", "wpa_supplicant", "bt",
                              "btdm_app", "nimble", "bluedroid", "net80211", "pp", "coexist",
                              "btbb", "esp_ieee802154", "ieee802154", "phy"})
RADIO_PREFIXES = ("esp_wifi_", "ieee80211_", "esp_ble_", "esp_bt_", "bt_", "wifi_", "ble_",
                  "esp_coex_", "esp_phy_", "nimble_", "bluedroid_", "btdm_", "wpa_supplicant_")


def radio_free(components, link_map, nm):
    """Keep disabled radio drivers out of both the bootloader and application."""
    require({"esp_system", "bootloader_support"}.intersection(components),
            "Missing ESP-IDF component list")
    require("Archive member included" in link_map, "Missing archive selection in link map")
    archives = set(re.findall(r"\blib([a-zA-Z0-9_]+)\.a\(", link_map))
    require(archives, "Link map has no selected archives")
    found = RADIO_COMPONENTS.intersection(archives.union(components))
    require(not found, f"Radio component in console build: {sorted(found)}")
    for line in nm.splitlines():
        parts = line.split()
        # Absolute symbols name ROM routines even if no driver was linked.
        if len(parts) == 3 and parts[1] not in ("A", "a"):
            require(not parts[2].startswith(RADIO_PREFIXES), f"Radio symbol in image: {parts[2]}")


def executable(path, panel=False):
    elf = path.with_suffix(".elf")
    data = elf.read_bytes()
    require(data[:6] == b"\x7fELF\x01\x01" and data[18:20] == b"\xf3\x00",
            "Expected a little-endian 32-bit RISC-V executable")
    require(int.from_bytes(data[36:40], "little") & 6 == 0, "Expected soft-float ABI")
    symbols = {}
    nm = output("riscv32-esp-elf-nm", elf)
    description = json.loads((path.parent / "project_description.json").read_text())
    radio_free(description["build_components"], path.with_suffix(".map").read_text(), nm)
    for line in nm.splitlines():
        parts = line.split()
        if len(parts) == 3 and parts[1] in ("T", "A", "b"):
            symbols[parts[2]] = int(parts[0], 16)
    entry = header(path.read_bytes())
    require(entry == int.from_bytes(data[24:28], "little") == symbols["call_start_cpu0"],
            "Image entry point differs from linked ESP-IDF startup")
    info = output("esptool", "--chip", TARGET["chip"], "image-info", path)
    for check in ("Checksum", "Validation hash"):
        require(re.search(rf"^{check}: \S+ \(valid\)$", info, re.M), f"Invalid {check}")
    require("Flash size: 8MB" in info and "Flash mode: DIO" in info, "Wrong image flash settings")
    if path.name == APP:
        require(f"ELF file SHA256: {digest(elf)}" in info, "Image does not match app ELF")
        require(f"ESP-IDF: {SDK['idf']['version']}" in info, "Wrong SDK in the image")
        required = {"app_main", "prpl_embedded_run", "prpl_fixed_slab"}
        lamp = {"panel_commit", "panel_input", "panel_encode", "panel_sample"}
        console = {"board_period", "board_uart_rx", "board_uart_tx"}
        require((required | (lamp if panel else console)) <= symbols.keys(),
                "Missing application or PRPL runtime symbols")
        if not panel:
            require(lamp.isdisjoint(symbols), "Unexpected panel driver in UART console")
    return symbols


def budget(layout, symbols):
    ram, = (row for row in layout if row["name"] == "DIRAM")
    total = ram["total"]
    reserved = symbols["_heap_start"] - symbols["_iram_start"]
    require(total == TARGET["ram_linker_bytes"] <= MODULE["internal_ram"], "Wrong linker RAM map")
    require(0 < ram["used"] <= reserved and ram["used"] + ram["free"] == total,
            "Inconsistent static RAM accounting")
    require(reserved + MODULE["stack"] < total, "Image and main stack exceed internal RAM")
    return {"linker_bytes": total, "static_sections": ram["used"], "with_padding": reserved,
            "main_stack": MODULE["stack"], "external_budget": MODULE["external_ram_budget"],
            "remaining_before_runtime": total - reserved - MODULE["stack"]}


def inspect(build, sdk, panel=False):
    settings = json.loads((build / "flasher_args.json").read_text())
    sizes = {name: (build / name).stat().st_size for name in LAYOUT.values()}
    check_layout(settings, sizes)
    check_partitions(sdk, build / TABLE)
    boot = executable(build / BOOT)
    app = executable(build / APP, panel)
    summary = json.loads(output("python", "-m", "esp_idf_size", "--format", "json2",
                                build / "prpl_console.map"))
    files = [{"offset": offset, "file": name, "bytes": sizes[name],
              "sha256": digest(build / name)} for offset, name in LAYOUT.items()]
    return {"files": files, "payload_bytes": sum(sizes.values()), "flash_bytes": MODULE["flash"],
            "factory_bytes": FACTORY_BYTES, "ram": budget(summary["layout"], app),
            "boot_entry": hex(boot["call_start_cpu0"]), "app_entry": hex(app["call_start_cpu0"]),
            "elf_sha256": digest(build / "prpl_console.elf")}
