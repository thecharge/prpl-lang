"""Review first-party setting access without collecting environment values."""

import argparse
import difflib
from pathlib import Path
import re
import tomllib

from check import POLICY, git_paths, read_source
from vendor import verified_git_files

INVENTORY = POLICY.with_name("readers.csv")
ENVIRONMENT = {
    ".rs": r"\b(?:env::(?:var|var_os|vars|vars_os)|(?:option_)?env!|\w+\.environment)\s*\(",
    ".py": r"\b(?:os\.(?:environb?|getenvb?)|from os import .*env)\b",
    ".c": r"\b(?:getenv|secure_getenv)\s*\(",
    ".go": r"\bos\.(?:Getenv|LookupEnv|Environ)\s*\(",
    ".js": r"\b(?:process\.env|Deno\.env|import\.meta\.env)\b",
    ".sh": r"\$\{?(?:PRPL_\w+|PATH|HOME|TMPDIR|CC|CARGO_\w+|RUST\w*)\b|\bprintenv\b",
    ".prpl": r"\benv\s*\(",
}
CONFIG = {
    ".rs": r"\b(?:prpl_config|toml)::|\b(?:Manifest|Config|Settings|PkgToml)::(?:load|read|parse)",
    ".py": r"\b(?:tomllib|configparser|yaml)\.|\b(?:api_config|proxy_config|worker_config)\b",
    ".js": r"\b(?:getConfiguration|readConfigFile)\s*\(",
    ".go": r"\bflag\.",
    ".sh": r"\bsource\s+|/\.env\b",
    ".prpl": r"\b(?:toml|yaml)\.parse\(",
}
ALIASES = {
    ".h": ".c", ".cpp": ".c", ".cc": ".c", ".tsx": ".js", ".jsx": ".js",
    ".mjs": ".js", ".cjs": ".js", ".ts": ".js",
}


def classify(path, source):
    suffix = Path(path).suffix
    language = ALIASES.get(suffix, suffix or ".sh")
    for kind, rules in (("environment", ENVIRONMENT), ("configuration", CONFIG)):
        pattern = rules.get(language)
        if pattern and (count := len(re.findall(pattern, source))):
            yield f"{path},{kind},{count}\n"


def inventory(staged):
    policy = tomllib.loads(read_source(POLICY, staged))["complexity"]
    vendor = verified_git_files(policy["vendor"], staged)
    extensions = {*policy["extensions"], ".prpl"}
    yield "source,access,occurrences\n"
    options = [] if staged else ["--others", "--exclude-standard"]
    for path in sorted(git_paths("ls-files", "--cached", *options)):
        if path in vendor or path.startswith(tuple(policy["copies"])):
            continue
        if Path(path).suffix in extensions or path.startswith(".githooks/"):
            yield from classify(path, read_source(path, staged))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--write", action="store_true")
    modes.add_argument("--staged", action="store_true")
    args = parser.parse_args()
    rows = list(inventory(args.staged))
    if args.write:
        INVENTORY.write_text("".join(rows))
    expected = read_source(INVENTORY, args.staged).splitlines(keepends=True)
    if expected != rows:
        print("".join(difflib.unified_diff(expected, rows, "reviewed", "detected")))
        raise SystemExit("Review configuration readers before updating readers.csv.")
    print(f"Verified {len(rows) - 1} configuration and environment entries.")


if __name__ == "__main__":
    main()
