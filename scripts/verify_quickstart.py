"""Generate the README from tests and replay its first-project commands."""

import argparse
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory

from staged_files import staged_files

ROOT = Path(__file__).resolve().parents[1]
GUIDE = Path("docs/generated/first-project.md")
README_TEST = Path("docs/readme_doc_test.prpl")
SKILLS = Path("docs/skills")
STARTER_SKILL = SKILLS / "prpl-programming/SKILL.md"
OUTPUTS = ("README.md", GUIDE, "docs/llms.txt", STARTER_SKILL)


def check_output(command, documented, result):
    if result.stderr:
        raise ValueError(f"Unexpected diagnostic for {command}: {result.stderr}")
    if documented is None:
        return
    expected = documented.splitlines()
    if command.startswith("test "):
        # The guide shows case results. The CLI also reports counts for this unit suite.
        count = len(expected)
        expected.extend([f"{count} passed, 0 failed, in both memory backends",
                         f"tiers: unit {count}, integration 0, e2e 0"])
    if result.stdout.splitlines() != expected:
        raise ValueError(f"Documented output differs for {command}.")


def replay(cli, guide, workspace):
    commands = re.findall(r"^```bash\nprpl ([^\n]+)\n```$", guide, re.MULTILINE)
    expected = ["init hello", "run --vm hello/main.prpl", "test --vm hello/main_test.prpl"]
    if commands != expected:
        raise ValueError(f"Expected {expected}, found {commands}.")
    outputs = re.findall(r"^```text\n(.*?)\n```$", guide, re.MULTILINE | re.DOTALL)
    if len(outputs) != 2:
        raise ValueError("The starter guide needs program output and a test result.")
    for command, output in zip(commands, [None, *outputs], strict=True):
        try:
            result = subprocess.run([cli, *command.split()], cwd=workspace, capture_output=True,
                                    text=True, timeout=30, check=True)
        except subprocess.SubprocessError as error:
            raise ValueError(f"Failed command prpl {command}: {error}") from error
        check_output(command, output, result)
    sources = re.findall(r"^```prpl\n(.*?)\n```$", guide, re.MULTILINE | re.DOTALL)
    actual = [(workspace / "hello" / name).read_text().rstrip()
              for name in ("greeting.prpl", "main_test.prpl")]
    if sources != actual:
        raise ValueError("The documented sources differ from the initialized project.")


def replay_skills(cli, checkout, generated):
    def inventory(root):
        return {file.relative_to(root) for file in (root / SKILLS).rglob("SKILL.md")}

    required = inventory(generated)
    if STARTER_SKILL not in required:
        raise ValueError(f"Missing generated skill: {STARTER_SKILL}")
    if required != inventory(checkout):
        raise ValueError(f"Programming skill inventory differs: {required ^ inventory(checkout)}")
    for path in sorted(required):
        guide = (checkout / path).read_text()
        try:
            fences = re.findall(r"^```(\w+)\n([\s\S]*?)\n```$", guide, re.MULTILINE)
            for language, example in fences:
                if language not in {"prpl", "text"} and (
                    language != "bash" or "\n" in example or not example.startswith("prpl ")
                ):
                    raise ValueError(f"Unsupported command block: {example}")
            with TemporaryDirectory(prefix="prpl-skill-") as work:
                replay(cli, guide, Path(work))
            if guide != (generated / path).read_text():
                raise ValueError("Skill differs from the generated guide.")
        except ValueError as error:
            raise ValueError(f"{path}: {error}") from error


def verify(cli, checkout, write=False):
    test = checkout / README_TEST
    with TemporaryDirectory(prefix="prpl-first-project-") as work:
        workspace = Path(work)
        subprocess.run([cli, "doc", "--readme", test], cwd=workspace, check=True)
        fragment = (workspace / GUIDE).read_text()
        readme = (workspace / "README.md").read_text()
        if readme.count(fragment) != 1:
            raise ValueError("The generated README must contain the tested quickstart exactly once.")
        replay(cli, fragment, workspace)
        reference = (workspace / "docs/llms.txt").read_text()
        if reference.count(fragment.strip()) != 1:
            raise ValueError("The developer reference must include the tested quickstart.")
        with TemporaryDirectory(prefix="prpl-developer-reference-") as reference_work:
            replay(cli, reference, Path(reference_work))
        if write:
            subprocess.run([cli, "doc", "--readme", test], cwd=checkout, check=True)
        replay_skills(cli, checkout, workspace)
        subprocess.run([cli, "doc", "--readme", "--check", test], cwd=checkout, check=True)


def verify_index(cli, checkout):
    with staged_files(checkout, [README_TEST, "docs/data", SKILLS, *OUTPUTS]) as staged:
        verify(cli, staged)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--write", action="store_true")
    mode.add_argument("--staged", action="store_true")
    args = parser.parse_args()
    cli = args.cli.resolve(strict=True)
    if args.staged:
        verify_index(cli, ROOT)
    else:
        verify(cli, ROOT, args.write)
    print("Verified the README and developer reference against fresh projects.")


if __name__ == "__main__":
    main()
