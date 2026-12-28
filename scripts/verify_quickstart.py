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
AGENT_SKILL = SKILLS / "prpl-agent-authoring/SKILL.md"
OUTPUTS = ("README.md", GUIDE, "docs/llms.txt", STARTER_SKILL, AGENT_SKILL)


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
    commands = re.findall(r"^```bash\n([^\n]+)\n```$", guide, re.MULTILINE)
    expected = ["prpl init hello", "prpl run --vm hello/main.prpl", "prpl test --vm hello/main_test.prpl",
                "prpl build hello/main.prpl -o greet", "./greet"]
    if commands != expected:
        raise ValueError(f"Expected {expected}, found {commands}.")
    outputs = re.findall(r"^```text\n(.*?)\n```$", guide, re.MULTILINE | re.DOTALL)
    if len(outputs) != 3 or outputs[0] != outputs[2]:
        raise ValueError("The starter guide needs matching VM and executable output and a test result.")
    for step, output in zip(commands, [None, outputs[0], outputs[1], None, outputs[2]], strict=True):
        command = step.removeprefix("prpl ")
        argv = [workspace / "greet"] if step == "./greet" else [cli, *command.split()]
        try:
            result = subprocess.run(argv, cwd=workspace, capture_output=True,
                                    text=True, timeout=30, check=True)
        except subprocess.SubprocessError as error:
            raise ValueError(f"Failed command prpl {command}: {error}") from error
        check_output(command, output, result)
    sources = re.findall(r"^```prpl\n(.*?)\n```$", guide, re.MULTILINE | re.DOTALL)
    actual = [(workspace / "hello" / name).read_text().rstrip()
              for name in ("greeting.prpl", "main_test.prpl")]
    if sources != actual:
        raise ValueError("The documented sources differ from the initialized project.")
    replay_edit(cli, workspace)


def replay_edit(cli, workspace):
    main = workspace / "hello/main.prpl"
    source = main.read_text()
    command = [cli, "run", "--vm", main]
    main.write_text(source.replace("`PRPL`", '"Ada"'))
    bad = subprocess.run(command, cwd=workspace, capture_output=True, text=True, timeout=30)
    if bad.returncode != 3 or "E001: unsupported quote delimiter (line 1)" not in bad.stderr:
        raise ValueError("The quote error did not point to the first line.")
    if "Replace double or single quotes with backticks" not in bad.stderr:
        raise ValueError("Missing backtick repair")
    main.write_text(source.replace("`PRPL`", "`Ada`"))
    good = subprocess.run(command, cwd=workspace, capture_output=True, text=True, timeout=30, check=True)
    check_output("run --vm hello/main.prpl", "Hello, Ada!", good)


def replay_agent_skill(cli, guide, workspace):
    sources = re.findall(r"^```prpl\n(.*?)\n```$", guide, re.MULTILINE | re.DOTALL)
    if len(sources) != 1:
        raise ValueError(f"Expected 1 PRPL source block in agent skill, found {len(sources)}.")
    subprocess.run([cli, "init", "hello"], cwd=workspace, capture_output=True,
                   text=True, timeout=30, check=True)
    manifest = workspace / "hello/pkg.toml"
    manifest.write_text(manifest.read_text().replace("level = 1", "level = 2"))
    (workspace / "hello/verify.prpl").write_text(sources[0] + "\n")

    pairs = re.findall(
        r"^```bash\n([^\n]+)\n```\n\n```text\n(.*?)\n```$",
        guide,
        re.MULTILINE | re.DOTALL,
    )
    expected = [
        "prpl sig hello",
        "prpl fmt --check hello/verify.prpl",
        "prpl check --json hello/verify.prpl",
        "prpl test --vm --json hello/verify.prpl",
        "prpl prove hello/verify.prpl",
        "prpl sec --json hello/verify.prpl",
    ]
    commands = [cmd for cmd, _ in pairs]
    if commands != expected:
        raise ValueError(f"Expected agent loop commands {expected}, found {commands}.")
    for step, documented in pairs:
        command = step.removeprefix("prpl ")
        try:
            result = subprocess.run([cli, *command.split()], cwd=workspace, capture_output=True,
                                    text=True, timeout=30, check=True)
        except subprocess.SubprocessError as error:
            raise ValueError(f"Failed command {step}: {error}") from error
        if result.stderr:
            raise ValueError(f"Unexpected diagnostic for {step}: {result.stderr}")
        if result.stdout.splitlines() != documented.splitlines():
            raise ValueError(f"Documented output differs for {step}.")


def replay_skills(cli, checkout, generated):
    def inventory(root):
        return {file.relative_to(root) for file in (root / SKILLS).rglob("SKILL.md")}

    required = inventory(generated)
    for skill in (STARTER_SKILL, AGENT_SKILL):
        if skill not in required:
            raise ValueError(f"Missing generated skill: {skill}")
    if required != inventory(checkout):
        raise ValueError(f"Programming skill inventory differs: {required ^ inventory(checkout)}")
    for path in sorted(required):
        guide = (checkout / path).read_text()
        try:
            fences = re.findall(r"^```(\w+)\n([\s\S]*?)\n```$", guide, re.MULTILINE)
            for language, example in fences:
                if language not in {"prpl", "text"} and (
                    language != "bash" or "\n" in example or not (example.startswith("prpl ") or example == "./greet")
                ):
                    raise ValueError(f"Unsupported command block: {example}")
            if path == STARTER_SKILL:
                with TemporaryDirectory(prefix="prpl-skill-") as work:
                    replay(cli, guide, Path(work))
            elif path == AGENT_SKILL:
                with TemporaryDirectory(prefix="prpl-agent-skill-") as work:
                    replay_agent_skill(cli, guide, Path(work))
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
