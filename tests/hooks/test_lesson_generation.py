"""Verify that changing the real CSV input changes the published lesson."""

from pathlib import Path
import shutil
import sys
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from verify_lessons import CSV_PROJECT, generate


def main(cli):
    with TemporaryDirectory() as directory:
        work = Path(directory)
        project = shutil.copytree(CSV_PROJECT, work / "input")
        csv = project / "readings.csv"
        original = csv.read_text()
        for attempt, data in enumerate((original.replace("North", "South"), original)):
            csv.write_text(data)
            run = work / str(attempt)
            run.mkdir()
            generated = generate(cli, run, project)
            for name, result in generated.items():
                published = (ROOT / name).read_text()
                if attempt == 0:
                    assert result != published and "South" in result, name
                else:
                    assert result == published, name


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(strict=True))
