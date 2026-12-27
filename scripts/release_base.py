"""One reviewed public release base for mutation and compatibility checks."""
from pathlib import Path
import re
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]
PIN = Path(__file__).with_suffix(".toml")


def read_pin(path=PIN):
    pin = tomllib.loads(path.read_text())
    for key, width in (("commit", 40), ("archive_sha256", 64), ("cli_sha256", 64)):
        if not re.fullmatch(r"[a-f0-9]{%d}" % width, pin[key]):
            raise ValueError(f"Invalid previous release {key}")
    if not re.fullmatch(r"v\d+\.\d+\.\d+(?:-[\w.]+)?", pin["tag"]):
        raise ValueError("Invalid previous release tag")
    if pin["tools"] not in (["prpl", "prpl-jq", "prpl-grep"], ["prpl", "prpl-jq", "prpl-grep", "prpl-task"]):
        raise ValueError("Invalid previous release tools")
    return pin


def check(git, version, pin):
    tags = git("tag", "--merged", "HEAD", "--sort=-version:refname", "--list", "v[0-9]*")
    if version in tags:
        if git("rev-parse", version + "^{}") != git("rev-parse", "HEAD"):
            raise ValueError("candidate tag moved")
        tags.remove(version)
    if tags[:1] != [pin["tag"]] or git("rev-parse", pin["tag"] + "^{}") != [pin["commit"]]:
        raise ValueError("Missing or stale previous release pin. Check merged tags and release_base.toml")
    if git("rev-parse", "HEAD") == [pin["commit"]]:
        raise ValueError("Cannot qualify against the current commit")
    return pin["commit"]


def previous_commit():
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=ROOT, text=True).splitlines()

    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    return check(git, "v" + version, read_pin())


if __name__ == "__main__":
    print(previous_commit())
