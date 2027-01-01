"""Generate the README from tests, replay all skills E2E, and enforce live coverage gates."""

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
AGENT_VERIFY_SKILL = SKILLS / "prpl-agent-verify-loop/SKILL.md"
DOMAIN_SKILL_NAMES = (
    "prpl-syntax-types",
    "prpl-testing",
    "prpl-pipes-and-data",
    "prpl-concurrency-async",
    "prpl-distributed-cluster",
    "prpl-verification-security",
    "prpl-decorators",
    "prpl-http-apis",
    "prpl-ffi-interop",
    "prpl-packages-config",
    "prpl-cli-tooling",
    "prpl-stdlib",
    "prpl-design-ui",
    "prpl-graph",
    "prpl-cpu-native",
    "prpl-gpu",
    "prpl-wasm",
    "prpl-embedded-mcu",
)
MAX_SKILL_TOKENS = 500
REQUIRED_CONSTRUCTS_AND_BACKENDS = (
    "|>",
    "cap ",
    "yield",
    "enum",
    "match",
    "where",
    "...",
    "or",
    "mem.limit",
    "proof",
    "requires",
    "ensures",
    "extern",
    "export",
    "each",
    "http.serve",
    "@stage",
    "prpl resume",
    "EvidenceLevel",
    "DesignTokens",
    "UiNode",
    "assets/ui/",
    "std/data",
    "std/graph",
    "pkg.toml",
    "prpl.lock",
    "--vm",
    "c11",
    "llvm",
    "wasm-lite",
    "wgsl",
    "spirv",
    "ptx",
    "hip",
    "--mcu",
    "thumb-freestanding-eabi",
    "riscv32-freestanding-none",
    "--container",
)
OUTPUTS = ("README.md", GUIDE, "docs/llms.txt", STARTER_SKILL, AGENT_SKILL, AGENT_VERIFY_SKILL)
SKILL_MANIFEST = """\
[package]
name = "skill_check"
version = "0.1.0"
level = 3

[capabilities]
fs = "read"
net = true
exec = false
env = false
ffi = true
gpu = true
stage = true
"""


def check_output(command, documented, result):
    if result.stderr:
        raise ValueError(f"Unexpected diagnostic for {command}: {result.stderr}")
    if documented is None:
        return
    expected = documented.splitlines()
    if command.startswith("test "):
        count = len(expected)
        expected.extend([
            f"{count} passed, 0 failed, in both memory backends",
            f"tiers: unit {count}, integration 0, e2e 0",
        ])
    if result.stdout.splitlines() != expected:
        raise ValueError(f"Documented output differs for {command}.")


def replay(cli, guide, workspace):
    commands = re.findall(r"^```bash\n([^\n]+)\n```$", guide, re.MULTILINE)
    expected = [
        "prpl init hello",
        "prpl run --vm hello/main.prpl",
        "prpl test --vm hello/main_test.prpl",
        "prpl build hello/main.prpl -o greet",
        "./greet",
    ]
    if commands != expected:
        raise ValueError(f"Expected {expected}, found {commands}.")
    outputs = re.findall(r"^```text\n(.*?)\n```$", guide, re.MULTILINE | re.DOTALL)
    if len(outputs) != 3 or outputs[0] != outputs[2]:
        raise ValueError("The starter guide needs matching VM and executable output and a test result.")
    for step, output in zip(commands, [None, outputs[0], outputs[1], None, outputs[2]], strict=True):
        command = step.removeprefix("prpl ")
        argv = [workspace / "greet"] if step == "./greet" else [cli, *command.split()]
        try:
            result = subprocess.run(argv, cwd=workspace, capture_output=True, text=True, timeout=30, check=True)
        except subprocess.SubprocessError as error:
            raise ValueError(f"Failed command prpl {command}: {error}") from error
        check_output(command, output, result)
    sources = re.findall(r"^```prpl\n(.*?)\n```$", guide, re.MULTILINE | re.DOTALL)
    actual = [(workspace / "hello" / name).read_text().rstrip() for name in ("greeting.prpl", "main_test.prpl")]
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


def replay_agent_authoring(cli, guide, workspace):
    subprocess.run([cli, "init", "hello"], cwd=workspace, capture_output=True, text=True, timeout=30, check=True)
    pairs = re.findall(r"^```bash\n([^\n]+)\n```\n\n```text\n(.*?)\n```$", guide, re.MULTILINE | re.DOTALL)
    if [cmd for cmd, _ in pairs] != ["prpl sig hello"]:
        raise ValueError(f"Expected ['prpl sig hello'], found {[cmd for cmd, _ in pairs]}.")
    step, documented = pairs[0]
    result = subprocess.run([cli, *step.removeprefix("prpl ").split()], cwd=workspace, capture_output=True, text=True, timeout=30, check=True)
    if result.stderr or result.stdout.splitlines() != documented.splitlines():
        raise ValueError(f"Documented output differs for {step}.")


def replay_agent_verify_loop(cli, guide, workspace):
    sources = re.findall(r"^```prpl\n(.*?)\n```$", guide, re.MULTILINE | re.DOTALL)
    if len(sources) != 1:
        raise ValueError(f"Expected 1 PRPL source block in verify loop skill, found {len(sources)}.")
    subprocess.run([cli, "init", "hello"], cwd=workspace, capture_output=True, text=True, timeout=30, check=True)
    manifest = workspace / "hello/pkg.toml"
    manifest.write_text(manifest.read_text().replace("level = 1", "level = 2"))
    (workspace / "hello/verify.prpl").write_text(sources[0] + "\n")
    pairs = re.findall(r"^```bash\n([^\n]+)\n```\n\n```text\n(.*?)\n```$", guide, re.MULTILINE | re.DOTALL)
    expected = [
        "prpl fmt --check hello/verify.prpl",
        "prpl check --json hello/verify.prpl",
        "prpl test --vm --json hello/verify.prpl",
        "prpl prove hello/verify.prpl",
        "prpl sec --json hello/verify.prpl",
    ]
    if [cmd for cmd, _ in pairs] != expected:
        raise ValueError(f"Expected verify loop commands {expected}, found {[cmd for cmd, _ in pairs]}.")
    for step, documented in pairs:
        result = subprocess.run([cli, *step.removeprefix("prpl ").split()], cwd=workspace, capture_output=True, text=True, timeout=30, check=True)
        if result.stderr:
            raise ValueError(f"Unexpected diagnostic for {step}: {result.stderr}")
        if result.stdout.splitlines() != documented.splitlines():
            raise ValueError(f"Documented output differs for {step}.")


def run_prpl_snippet(cli, snippet):
    with TemporaryDirectory(prefix="prpl-skill-e2e-") as work:
        root = Path(work)
        (root / "pkg.toml").write_text(SKILL_MANIFEST, encoding="utf-8")
        sample = root / "sample.prpl"
        sample.write_text(snippet + "\n", encoding="utf-8")
        subprocess.run([cli, "fmt", "--check", sample], cwd=root, capture_output=True, text=True, timeout=30, check=True)
        subprocess.run([cli, "check", sample], cwd=root, capture_output=True, text=True, timeout=30, check=True)
        if re.search(r"^\s*test\s+`", snippet, re.MULTILINE):
            subprocess.run([cli, "test", "--vm", sample], cwd=root, capture_output=True, text=True, timeout=30, check=True)
        else:
            subprocess.run([cli, "run", "--vm", sample], cwd=root, capture_output=True, text=True, timeout=30, check=True)
        if re.search(r"^\s*prove\s+`", snippet, re.MULTILINE):
            subprocess.run([cli, "prove", sample], cwd=root, capture_output=True, text=True, timeout=30, check=True)


def replay_domain_skill(cli, guide, checkout):
    fences = re.findall(r"^```(\w+)\n([\s\S]*?)\n```$", guide, re.MULTILINE)
    executed = 0
    for language, example in fences:
        if language == "prpl":
            run_prpl_snippet(cli, example)
            executed += 1
        elif language == "bash":
            command = example.removeprefix("prpl ").split()
            if command[:2] in (["graph", "index"], ["graph", "gates"], ["graph", "triage"], ["graph", "status"]):
                with TemporaryDirectory(prefix="prpl-skill-graph-") as work:
                    subprocess.run([cli, "init", "hello"], cwd=work, capture_output=True, text=True, timeout=30, check=True)
                    if command[:2] != ["graph", "index"]:
                        subprocess.run([cli, "graph", "index"], cwd=Path(work) / "hello", capture_output=True, text=True, timeout=30, check=True)
                    subprocess.run([cli, *command], cwd=Path(work) / "hello", capture_output=True, text=True, timeout=30, check=True)
            else:
                subprocess.run([cli, *command], cwd=checkout, capture_output=True, text=True, timeout=30, check=True)
    return executed


def extract_compiler_decorators():
    decorators = set()
    sources = (
        ("crates/prpl-check/src/levels.rs", r'"([a-z_]+)"'),
        ("crates/prpl-check/src/lint.rs", r'has\("([a-z_]+)"\)|"([a-z_]+)"\s*(?:=>|if)'),
        ("crates/prpl-expand/src/decorators.rs", r'\b(?:d|dec)\.name == "([a-z_]+)"|^\s+"([a-z_]+)"\s*=>'),
        ("crates/prpl-expand/src/decorators/http_routes.rs", r'\b(?:d|dec)\.name == "([a-z_]+)"|^\s+"([a-z_]+)"\s*=>'),
        ("crates/prpl-constants/src/lib.rs", r'ESCAPE_HATCH_DECORATORS.*?=\s*&\[(.*?)\]'),
        ("crates/prpl-test/src/mutate.rs", r'\bd\.name == "([a-z_]+)"'),
        ("crates/prpl-test/src/runner.rs", r'"(unit|integration|e2e)"\s*=>'),
    )
    for rel, pattern in sources:
        text = (ROOT / rel).read_text(encoding="utf-8")
        if rel.endswith("levels.rs"):
            m = re.search(r"fn check_decorators[\s\S]*?\n\}", text)
            text = m.group(0) if m else ""
        if rel.endswith("lib.rs"):
            m = re.search(pattern, text, re.DOTALL)
            if m:
                decorators.update(re.findall(r'"([a-z_]+)"', m.group(1)))
            continue
        for match in re.finditer(pattern, text, re.MULTILINE):
            for group in match.groups():
                if group:
                    decorators.add(group)
    return sorted(decorators)


def _verify_live_surface_coverage(checkout, combined):
    catalog_src = (ROOT / "crates/prpl-stdlib-meta/src/catalog.rs").read_text(encoding="utf-8")
    mod_names = re.findall(r'^\s+\("([a-z0-9_]+)",\s+[A-Z0-9_a-z:]+\),$', catalog_src, re.MULTILINE)
    stdlib_skill = (checkout / SKILLS / "prpl-stdlib/SKILL.md").read_text(encoding="utf-8")
    llms_txt = (checkout / "docs/llms.txt").read_text(encoding="utf-8")
    missing_mods = [m for m in mod_names if f"`std/{m}`" not in stdlib_skill or f"`std/{m}`" not in llms_txt]
    if missing_mods:
        raise ValueError(f"Missing live stdlib modules in prpl-stdlib/SKILL.md or docs/llms.txt: {missing_mods}")

    cli_src = (ROOT / "crates/prpl-config/src/cli.rs").read_text(encoding="utf-8")
    cli_cmds = re.findall(r'^\s+name:\s+"([a-z0-9_-]+)",$', cli_src, re.MULTILINE)
    missing_cmds = [c for c in cli_cmds if f"prpl {c}" not in combined]
    if missing_cmds:
        raise ValueError(f"Missing live CLI subcommands in docs/skills/*/SKILL.md: {missing_cmds}")

    decorators = extract_compiler_decorators()
    missing_decs = [d for d in decorators if f"@{d}" not in combined]
    if missing_decs:
        raise ValueError(f"Missing live compiler decorators in docs/skills/*/SKILL.md: {missing_decs}")


def verify_skill_coverage_and_tokens(checkout, required):
    all_text = []
    skill_tokens = []
    for path in sorted(required):
        body = (checkout / path).read_text(encoding="utf-8")
        c4_tokens = len(body) // 4
        ws_tokens = len(body.split())
        if c4_tokens > MAX_SKILL_TOKENS or ws_tokens > MAX_SKILL_TOKENS:
            raise ValueError(
                f"{path} exceeds hard {MAX_SKILL_TOKENS}-token ceiling "
                f"(chars/4={c4_tokens}, words={ws_tokens})."
            )
        all_text.append(body)
        skill_tokens.append(c4_tokens)
    combined = "\n".join(all_text)
    missing_constructs = [m for m in REQUIRED_CONSTRUCTS_AND_BACKENDS if m not in combined]
    if missing_constructs:
        raise ValueError(f"Skill suite missing required PRPL constructs/backends: {missing_constructs}")

    _verify_live_surface_coverage(checkout, combined)

    total_tokens = sum(skill_tokens)
    max_pair = sum(sorted(skill_tokens, reverse=True)[:2])
    if max_pair * 2 >= total_tokens:
        raise ValueError(
            f"Largest 2-skill pair ({max_pair} tokens) must stay under 50% of full bundle ({total_tokens} tokens)."
        )


def check_skill_fences(guide):
    fences = re.findall(r"^```(\w+)\n([\s\S]*?)\n```$", guide, re.MULTILINE)
    for language, example in fences:
        if language not in {"prpl", "text"} and (
            language != "bash"
            or "\n" in example
            or not (example.startswith("prpl ") or example == "./greet")
        ):
            raise ValueError(f"Unsupported command block: {example}")


def replay_skills(cli, checkout, generated):
    def inventory(root):
        return {file.relative_to(root) for file in (root / SKILLS).rglob("SKILL.md")}

    required = inventory(generated)
    expected_skills = {
        STARTER_SKILL,
        AGENT_SKILL,
        AGENT_VERIFY_SKILL,
        *(SKILLS / name / "SKILL.md" for name in DOMAIN_SKILL_NAMES),
    }
    missing = expected_skills - required
    if missing:
        raise ValueError(f"Missing generated skill(s): {sorted(missing)}")
    if required != inventory(checkout):
        raise ValueError(f"Programming skill inventory differs: {required ^ inventory(checkout)}")
    executed_snippets = 0
    for path in sorted(required):
        guide = (checkout / path).read_text(encoding="utf-8")
        try:
            check_skill_fences(guide)
            if path == STARTER_SKILL:
                with TemporaryDirectory(prefix="prpl-skill-") as work:
                    replay(cli, guide, Path(work))
                executed_snippets += 2
            elif path == AGENT_SKILL:
                with TemporaryDirectory(prefix="prpl-agent-skill-") as work:
                    replay_agent_authoring(cli, guide, Path(work))
            elif path == AGENT_VERIFY_SKILL:
                with TemporaryDirectory(prefix="prpl-agent-verify-") as work:
                    replay_agent_verify_loop(cli, guide, Path(work))
                executed_snippets += 1
            else:
                executed_snippets += replay_domain_skill(cli, guide, checkout)
            if guide != (generated / path).read_text(encoding="utf-8"):
                raise ValueError("Skill differs from the generated guide.")
        except (ValueError, subprocess.CalledProcessError) as error:
            detail = error.stderr if isinstance(error, subprocess.CalledProcessError) else error
            raise ValueError(f"{path}: {detail}") from error
    verify_skill_coverage_and_tokens(checkout, required)
    return len(required), executed_snippets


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
        skill_count, snippet_count = replay_skills(cli, checkout, workspace)
        subprocess.run([cli, "doc", "--readme", "--check", test], cwd=checkout, check=True)
        return skill_count, snippet_count


def verify_index(cli, checkout):
    with staged_files(checkout, [README_TEST, "docs/data", SKILLS, *OUTPUTS]) as staged:
        for rel in ("crates", "runtime", "examples", "assets", "formal"):
            dst = staged / rel
            src = checkout / rel
            if not dst.exists() and src.exists():
                dst.symlink_to(src)
        return verify(cli, staged)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--write", action="store_true")
    mode.add_argument("--staged", action="store_true")
    args = parser.parse_args()
    cli = args.cli.resolve(strict=True)
    if args.staged:
        skill_count, snippet_count = verify_index(cli, ROOT)
    else:
        skill_count, snippet_count = verify(cli, ROOT, args.write)
    print(
        f"Verified README, developer reference, and {skill_count} skills "
        f"({snippet_count} PRPL snippets executed E2E, <= {MAX_SKILL_TOKENS} tokens/skill)."
    )


if __name__ == "__main__":
    main()
