"""Load only the reviewed generic SPI 03h second stage from rp2040-boot2 0.3.0."""
from hashlib import sha256
from io import BytesIO
from pathlib import Path
import tarfile
import tempfile
from urllib.request import urlopen

from release_receipts import ROOT

NAME = "rp2040-boot2-0.3.0"
ARCHIVE = "7c92f344f63f950ee36cf4080050e4dce850839b9175da38f9d2ffb69b4dbb21"
BOOT = "fe26df86b0c1af0b68c29bf26542655bf2bc7fd4961cf7a818cc6ec602e0ed14"


def verify(data):
    if len(data) != 256 or sha256(data).hexdigest() != BOOT:
        raise ValueError("Invalid RP2040 second stage")
    return data


def extract(data):
    if sha256(data).hexdigest() != ARCHIVE:
        raise ValueError("Unreviewed RP2040 archive")
    with tarfile.open(fileobj=BytesIO(data), mode="r:gz") as archive:
        member = archive.getmember(f"{NAME}/bin/boot2_generic_03h.padded.bin")
        if not member.isfile() or member.size != 256:
            raise ValueError("Expected RP2040 second stage")
        return verify(archive.extractfile(member).read())


def generic_spi():
    root = ROOT/"target"
    root.mkdir(exist_ok=True)
    path = root/(NAME+".crate")
    if path.exists():
        return extract(path.read_bytes())
    with urlopen(f"https://static.crates.io/crates/rp2040-boot2/{NAME}.crate", timeout=30) as reply:
        data = reply.read(1024*1024)
    code = extract(data)
    with tempfile.TemporaryDirectory(dir=root) as work:
        stage = Path(work)/path.name
        stage.write_bytes(data)
        stage.replace(path)
    return code
