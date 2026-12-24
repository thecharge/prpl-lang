"""Reset a preprogrammed board and request one explicitly selected panel run."""
import argparse
import json
from pathlib import Path
import time

from board import digest, require
from capture import connection
from panel_trace import verify


def arm(port, elf):
    prefix = b"PRPL_PANEL elf="
    expected = prefix + elf.encode("ascii") + b"\r\n"
    end = time.monotonic() + 10
    while time.monotonic() < end:
        line = port.read_until(b"\n", 256)
        if line.startswith(prefix):
            require(line == expected, "Unexpected panel image")
            require(port.write(b"S") == 1, "Failed to arm panel")
            return line
    raise ValueError("Missing panel banner")


def record(port, elf, out):
    out.write(arm(port, elf))
    end = time.monotonic() + 70
    while time.monotonic() < end:
        line = port.read_until(b"\n", 128)
        if not line:
            continue
        require(line.startswith((b"P ", b"PANEL_")) and line.endswith(b"\r\n"),
                "Malformed panel frames")
        out.write(line)
        if line.startswith(b"PANEL_"):
            return
    raise ValueError("Panel did not finish")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reset-port", required=True)
    parser.add_argument("--receipt", required=True, type=Path)
    parser.add_argument("--receipt-sha256", required=True)
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    require(digest(args.receipt) == args.receipt_sha256, "Receipt does not match approval")
    manifest = json.loads(args.receipt.read_bytes())
    require(manifest.get("profile") == "button-lamp", "Expected a panel build")
    elf = manifest["image"]["elf_sha256"]
    with args.out.open("xb") as out, connection(args.reset_port) as port:
        record(port, elf, out)
    print(json.dumps(verify(args.out.read_text(encoding="ascii").splitlines(), elf), indent=2))


if __name__ == "__main__":
    main()
