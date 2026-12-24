"""List Linux USB serial metadata without opening a device or inferring the attached MCU."""

import json
from pathlib import Path
import re
import sys

TTY = Path("/sys/class/tty")


def usb_id(device):
    for parent in device.parents:
        vendor = parent / "idVendor"
        if vendor.is_file():
            vid = vendor.read_text(encoding="ascii").strip()
            pid = (parent / "idProduct").read_text(encoding="ascii").strip()
            if re.fullmatch(r"[a-fA-F0-9]{4}:[a-fA-F0-9]{4}", f"{vid}:{pid}"):
                return f"{vid}:{pid}".lower()
            break
    return None


def inspect_port(entry):
    result = {"port": f"/dev/{entry.name}", "usb_id": None, "driver": None,
              "mcu": None, "module": None, "board_revision": None}
    try:
        device = (entry / "device").resolve(strict=True)
        result["usb_id"] = usb_id(device)
        driver = device / "driver"
        if driver.is_symlink():
            result["driver"] = driver.resolve(strict=True).name
    except (OSError, UnicodeError):
        # A port can disappear while sysfs is being read. Never try opening it instead.
        pass
    return result


def discover(root=TTY):
    candidates = sorted(p for p in root.iterdir() if re.fullmatch(r"tty(?:USB|ACM)\d+", p.name))
    return {"source": "linux-sysfs", "ports": [inspect_port(p) for p in candidates]}


if __name__ == "__main__":
    if len(sys.argv) != 1:
        sys.exit("This command only reads Linux sysfs and accepts no device arguments.")
    try:
        print(json.dumps(discover(), indent=2))
    except OSError as error:
        sys.exit(f"Cannot list Linux serial metadata: {error}")
