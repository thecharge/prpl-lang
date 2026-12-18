"""Generate the portal lessons from the starter and typed CSV execution tests."""

import argparse
import csv
import io
import json
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
CSV_PROJECT = ROOT / "examples/typed_files/csv_rows"


def execute(cli, project, expected_code):
    results = []
    for engine in (["--vm"], []):
        run = subprocess.run([cli, "run", *engine, "main.prpl"], cwd=project, text=True,
                             capture_output=True, timeout=60)
        if run.returncode != expected_code:
            raise ValueError(f"{engine}: exit {run.returncode}, expected {expected_code}: {run.stderr}")
        results.append((run.stdout, run.stderr))
    if results[0] != results[1]:
        raise ValueError(f"Native and VM lesson results differ: {results}")
    return "".join(results[0]).strip()


def invalid_csv(original):
    rows = list(csv.reader(io.StringIO(original)))
    rows[1][rows[0].index("count")] = "bad"
    result = io.StringIO()
    csv.writer(result, lineterminator="\n").writerows(rows)
    return result.getvalue()


def verify_csv(cli, work, csv_project):
    project = shutil.copytree(csv_project, work / "csv")
    path = project / "readings.csv"
    original = path.read_text()
    good = execute(cli, project, 0)
    bad_input = invalid_csv(original)
    path.write_text(bad_input)
    error = execute(cli, project, 1)
    path.write_text(original)
    if error != "[0].count: expected int" or good != execute(cli, project, 0):
        raise ValueError(f"CSV field validation or recovery failed: {error}")
    source = (project / "main.prpl").read_text()
    lesson = {"entry": "main.prpl", "edit": path.name, "files": {"main.prpl": source, path.name: original}}
    return lesson, good, bad_input, error


def generate(cli, work, csv_project=CSV_PROJECT):
    subprocess.run([cli, "init", "hello"], cwd=work, check=True, capture_output=True)
    hello = work / "hello"
    if execute(cli, hello, 0) != "Hello, PRPL!":
        raise ValueError("The starter greeting changed.")
    starter = {"entry": "main.prpl", "edit": "main.prpl",
               "files": {name: (hello / name).read_text() for name in ("main.prpl", "greeting.prpl", "pkg.toml")}}
    lesson, good, bad_input, error = verify_csv(cli, work, csv_project)
    data = json.dumps({"starter": starter, "csv": lesson}, indent=2) + "\n"
    document = f"""# Validate a CSV field

Use the first row for field names. Declare the expected field types in a PRPL record.
Edit the count and select Run. Reset restores the sample data.

```csv
{lesson["files"]["readings.csv"].rstrip()}
```

Run this program beside `readings.csv`.

```prpl
{lesson["files"]["main.prpl"].rstrip()}
```

The valid row prints this line.

```text
{good}
```

Try a word in the count field.

```csv
{bad_input.rstrip()}
```

The program reports the first row and the field that failed validation.

```text
{error}
```

[Edit the full program in the IDE](../ide/index.html#project=csv_rows).

## Explore a typed row

Add a line after the last assignment. Type `row.` to see `station`, `count`, and `online`.
Hover over their uses to see `text`, `int`, and `bool`, respectively.
Type `station.upp` to find `upper`. Remove the unfinished line before continuing.

Rename `station` to `city` in the record. Type `row.` again and check that `city` replaces `station`.
Correct the remaining references. Type `city.upp` to find the same method. Undo the changes.

Open the AST panel. Change the first field in the destructuring assignment to `station: label`.
The binding changes to `label`. Its span gives the starting byte and the first byte after the name.
Use `label` in the next assignment. Type `label.upp` to check the text method again.
Undo the edits and check that the original binding returns.
"""
    return {"scripts/pages_assets/lessons.json": data, "docs/guides/typed-csv.md": document}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    with TemporaryDirectory() as directory:
        for name, content in generate(args.compiler.resolve(strict=True), Path(directory)).items():
            path = ROOT / name
            if args.write:
                path.write_text(content)
            elif not path.is_file() or path.read_text() != content:
                raise SystemExit(f"Lesson drift: {name}")
    print("Both engines passed the starter, typed CSV, invalid count, and recovery.")
