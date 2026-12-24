"""Build the C61 SDK console in a new directory. No serial operations."""
import argparse
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import tomllib

from board import BOARD, DEMO, HERE, MODULE, ROOT, SDK, TARGET, check_board, digest, pinmap, require
from image import inspect, output


def archive(directory, pin):
    path = directory / pin["archive"]
    require(digest(path) == pin["sha256"], f"Wrong SDK archive digest for {path.name}")


def sdk_environment(base):
    idf = SDK["idf"]
    sdk = base / ("esp-idf-" + idf["version"])
    tools = base / "tools"
    venv = base / "venv"
    archive(base / "downloads", idf)
    for pin in SDK["tools"].values():
        archive(tools / "dist", pin)
    require(digest(tools / "espidf.constraints.v6.1.txt") == idf["constraints"],
            "Unexpected ESP-IDF Python constraints")
    gcc = tools / "tools/riscv32-esp-elf" / SDK["tools"]["riscv32-esp-elf"]["version"]
    rom = tools / "tools/esp-rom-elfs" / SDK["tools"]["esp-rom-elfs"]["version"]
    require((rom / "esp32c61_rev100_rom.elf").is_file(), "Missing C61 rev 1.0 ROM symbols")
    paths = [gcc / "riscv32-esp-elf/bin", venv / "bin", sdk / "tools"]
    os.environ.update(IDF_TARGET=TARGET["chip"], IDF_PATH=str(sdk), IDF_TOOLS_PATH=str(tools),
                      IDF_COMPONENT_MANAGER="0", IDF_CCACHE_ENABLE="0", ESP_ROM_ELF_DIR=str(rom),
                      IDF_PYTHON_ENV_PATH=str(venv), PATH=os.pathsep.join(map(str, paths)) +
                      os.pathsep + os.environ["PATH"])
    for name, folder in (("riscv32-esp-elf-gcc", paths[0]), ("python", paths[1]),
                         ("ninja", paths[1]), ("esptool", paths[1]), ("idf.py", paths[2])):
        require(shutil.which(name) == str(folder / name), f"Missing pinned tool {name}")
    require(output("idf.py", "--version").strip() == "ESP-IDF " + idf["version"], "Wrong IDF")
    require(SDK["tools"]["riscv32-esp-elf"]["version"] in output("riscv32-esp-elf-gcc", "--version"),
            "Wrong RISC-V toolchain")
    return sdk


def check_config(config):
    expected = {"IDF_TARGET": TARGET["chip"], "IDF_FIRMWARE_CHIP_ID": TARGET["chip_id"],
                "ESP32C61_REV_MIN_FULL": TARGET["revision"], "IDF_TOOLCHAIN": "gcc",
                "ESPTOOLPY_FLASHSIZE": "8MB", "ESP_DEFAULT_CPU_FREQ_MHZ": MODULE["clock_hz"] // 10**6,
                "ESP_MAIN_TASK_STACK_SIZE": MODULE["stack"], "PARTITION_TABLE_SINGLE_APP": True,
                "SPIRAM_USE_MEMMAP": True, "SPIRAM_MEMTEST": True, "SPIRAM_BOOT_INIT": True,
                "ESP_CONSOLE_UART_DEFAULT": True, "ESP_CONSOLE_UART_BAUDRATE": MODULE["baud"],
                "APP_RETRIEVE_LEN_ELF_SHA": 64, "APP_REPRODUCIBLE_BUILD": True}
    for key, value in expected.items():
        require(config.get(key) == value, f"Unexpected CONFIG_{key} for C61")


def flags(build, panel):
    response = build / "toolchain/cflags"
    options = shlex.split(response.read_text())
    for name in ("march", "mtune"):
        actual = [arg for arg in options if arg.startswith(f"-{name}=")]
        require(actual == [f"-{name}={TARGET[name]}"], f"Wrong C61 {name} option")
    gcc = "riscv32-esp-elf-gcc"
    compiled = output(gcc, "@" + str(response), "-Q", "--help=target")
    abi = re.search(r"-mabi=\s+(\w+)", compiled)
    require(abi and abi[1] == TARGET["abi"], "Wrong RISC-V ABI")
    commands = json.loads((build / "compile_commands.json").read_text())
    files = ("panel_app.c", "panel.c") if panel else ("app.c", "telemetry.c")
    for file in ("console_port.c", *files):
        entry, = (row for row in commands if Path(row["file"]) == HERE / "main" / file)
        args = shlex.split(entry["command"])
        require(args[0] == shutil.which(gcc) and "@" + str(response) in args,
                f"Missing C61 toolchain options for {file}")
        require(not any(a.startswith(("-march=", "-mabi=", "-mtune=")) for a in args),
                f"Unexpected architecture override for {file}")


def compile_console(cli, build, panel):
    check_board(json.loads(output(cli, "config", "--board", BOARD, "--json")))
    program = build / "prpl"
    program.mkdir(parents=True)
    source = HERE / "panel" if panel else DEMO
    subprocess.run([cli, "build", "--mcu", TARGET["chip"], source / "main.prpl",
                    "-o", program / "console.o"], check=True, timeout=120)
    (program / "pinmap.h").write_text(pinmap())
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    subprocess.run(["idf.py", "-C", HERE, "-B", build, "-D", f"SDKCONFIG={build / 'sdkconfig'}",
                    "-D", "IDF_TARGET=" + TARGET["chip"], "-D", "PROJECT_VER=" + version,
                    "-D", f"PRPL_PANEL={int(panel)}", "reconfigure"], check=True, timeout=180)
    check_config(json.loads((build / "config/sdkconfig.json").read_text()))
    flags(build, panel)
    subprocess.run(["ninja", "-C", build, "-j", "3", "all"], check=True, timeout=900)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("prpl", type=Path)
    parser.add_argument("sdk", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--panel", action="store_true", help="Link the onboard button and LED exercise")
    args = parser.parse_args()
    require(not args.out.exists(), "Use a fresh build directory")
    cli = args.prpl.resolve(strict=True)
    build = args.out.resolve()
    before = digest(cli)
    sdk = sdk_environment(args.sdk.resolve(strict=True))
    compile_console(cli, build, args.panel)
    details = inspect(build, sdk, args.panel)
    require(before == digest(cli), "PRPL changed during the SDK build")
    result = {"prpl_sha256": before, "sdk_sha256": digest(HERE / "sdk.toml"),
              "board_sha256": digest(BOARD), "target": TARGET, "image": details,
              "physical_run": False}
    if args.panel:
        result["profile"] = "button-lamp"
    name = "panel.json" if args.panel else "console.json"
    with (build / name).open("x") as stream:
        json.dump(result, stream, indent=2)
        stream.write("\n")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
