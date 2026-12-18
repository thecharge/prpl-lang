"""Document the exact invariant expressions passed to Apalache."""

import re


def reference(directory, specs):
    lines = [
        "# Concurrency model checks", "",
        "Quint typechecks each model and runs its example transitions.",
        "Apalache checks the listed invariants up to the stated number of steps.",
        "These bounds apply to the model's states and transitions.", "",
        "An invariant is a condition that must hold after each step.",
        "Install Quint and Java, or build the project toolchain image with Docker.",
        "Run the checks from the repository root.", "",
        "```sh", "python3 -B formal/quint/verify_quint.py", "```", "",
        "| Model | Maximum steps | Checked invariants |", "| --- | ---: | --- |",
    ]
    for filename, module, steps in specs:
        source = (directory / filename).read_text()
        expression = re.search(r"^\s*val inv_all: bool = (.+)$", source, re.MULTILINE)
        if not expression:
            raise ValueError(f"{module} needs a documented invariant.")
        members = expression[1].split(" and ")
        for name in members:
            if not re.fullmatch(r"inv_\w+", name) or f"val {name}: bool =" not in source:
                raise ValueError(f"Unknown invariant in {module}: {name}")
        invariants = ", ".join(f"`{name}`" for name in members)
        lines.append(f"| `{filename}` | {steps} | {invariants} |")
    return "\n".join(lines) + "\n"


def check_reference(directory, specs, write):
    page = directory.parents[1] / "docs/guides/concurrency-models.md"
    expected = reference(directory, specs)
    if write:
        page.write_text(expected)
    elif page.read_text() != expected:
        raise ValueError("Concurrency reference drift. Run verify_quint.py with --write-docs.")
