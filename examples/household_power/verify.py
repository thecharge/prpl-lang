"""Verify the UCI archive and compare the PRPL meter analysis with an independent reader."""

import argparse
import csv
from datetime import date, time
from decimal import Decimal
import hashlib
import io
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

ARCHIVE = "9f84b46ade8a2d8e1286ec4b2b6c2987a45a755c59f263be3b3b3d10dfbda3ff"
MEMBER = "household_power_consumption.txt"
CONTENT = "4259c9d7ece5dbee9ab8d53682baac68d791c864f0f64a52b4043cb3b90894b7"
CREDIT = ("Hebrail & Berard (2006), Individual Household Electric Power Consumption, "
          "UCI, https://doi.org/10.24432/C58K54, CC BY 4.0 "
          "https://creativecommons.org/licenses/by/4.0/ . Filtered and aggregated here.")


def extract(path, destination):
    with path.open("rb") as source:
        payload = source.read(20640917)
    if len(payload) != 20640916 or hashlib.sha256(payload).hexdigest() != ARCHIVE:
        raise ValueError("UCI ZIP length or SHA-256 mismatch")
    print(CREDIT, flush=True)
    with zipfile.ZipFile(io.BytesIO(payload)) as archive:
        with archive.open(MEMBER) as source, destination.open("xb") as target:
            shutil.copyfileobj(source, target)
    with destination.open("rb") as source:
        if hashlib.file_digest(source, "sha256").hexdigest() != CONTENT:
            raise ValueError("UCI member SHA-256 mismatch")


def integer(number):
    result = int(number)
    if number != result:
        raise ValueError("nonintegral conversion")
    return result


def reference(path):
    daily = {}
    totals = [0] * 4
    invalid = 0
    profile = [0] * 1440
    days = 0
    with path.open(encoding="ascii", newline="") as stream:
        reader = csv.reader(stream, delimiter=";")
        next(reader)
        for rows, fields in enumerate(reader, 1):
            d, m, y = map(int, fields[0].split("/"))
            stamp = date(y, m, d)
            clock = time.fromisoformat(fields[1])
            slot = clock.hour * 60 + clock.minute
            slots = daily.setdefault(stamp, {})
            if slot in slots or clock.second or len(fields) != 9:
                raise ValueError(f"bad clock or record at row {rows}")
            slots[slot] = None
            if any(v in {"?", ""} for v in fields[2:]):
                invalid += 1
                continue
            watts = integer(Decimal(fields[2]) * 1000)
            totals[0] += watts
            for index in range(1, 4):
                totals[index] += integer(Decimal(fields[index + 5]) * 60)
            slots[slot] = watts
    for slots in daily.values():
        if len(slots) == 1440 and None not in slots.values():
            days += 1
            for i, reading in slots.items():
                profile[i] += reading
    facts = rows, invalid, rows - invalid, days, totals[0], profile.index(min(profile)), profile.index(max(profile)), max(profile)
    if facts != (2075259, 25979, 2049280, 1358, 2237024862, 235, 1251, 2683270):
        raise ValueError(f"unexpected independent measurements {facts}")
    return [f"rows {rows} {invalid} {rows - invalid} {days}",
            "watt_minutes " + " ".join(map(str, totals + [totals[0] - sum(totals[1:])])),
            f"profile {days} {facts[5]} {facts[6]} {facts[7]}", f"sums {profile}"]


def verify(binary, path):
    expected = reference(path)
    for size in (65536, 4093):
        result = subprocess.run([binary, path.name, str(size), "0"], cwd=path.parent, text=True,
                                capture_output=True, check=True, timeout=180)
        if result.stdout.splitlines() != expected or result.stderr:
            raise ValueError(f"unexpected PRPL report for block size {size}")
        print(f"{size} bytes, matched all 1,440 minutes and totals")
    print("\n".join(expected[:3]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--keep", type=Path, help="save verified input under a new filename")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        path = Path(work) / MEMBER
        extract(args.archive, path)
        verify(args.binary.resolve(), path)
        if args.keep:
            with path.open("rb") as source, args.keep.open("xb") as target:
                shutil.copyfileobj(source, target)


if __name__ == "__main__":
    main()
