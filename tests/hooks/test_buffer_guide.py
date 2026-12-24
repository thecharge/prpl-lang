"""Compile the published shared-library examples in a clean directory."""

from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tempfile


def snippets(language):
    return re.findall(r"^```" + language + r"\n(.*?)^```$", GUIDE, re.S | re.M)


def check(work, cli):
    math, series = snippets("prpl local")
    (work / "math_lib.prpl").write_text(math)
    (work / "main.c").write_text(snippets("c")[0])
    fixtures = Path("tests/language/native_buffers")
    assert series == (fixtures / "series.prpl").read_text()
    shutil.copytree(fixtures, work / fixtures)
    (work / "python").mkdir()
    for module in ["prpl_buffers", "prpl_interop_messages", "prpl_arrow"]:
        shutil.copyfile(f"python/{module}.py", work / "python" / f"{module}.py")
    for commands in snippets("bash"):
        for line in commands.splitlines():
            args = shlex.split(line)
            if args[0] == "prpl":
                args[0] = cli
            output = subprocess.check_output(args, cwd=work, timeout=60, text=True)
            if args[0] == "./call_prpl":
                assert output == "result = 45\n"
    if sys.argv[2:] == ["--native-only"]:
        return
    scalar, vector, arrow = snippets("python")
    for code, expected in [
        (scalar, "result = 45\n"),
        (vector, "[8, 6, 4]\n[9, 7, 5]\n"),
        (arrow, "1\n[True, True]\n{'qty': [2, None, 6]} 0\n1\n"),
    ]:
        result = subprocess.check_output([sys.executable, "-B", "-c", code], cwd=work, text=True)
        assert result == expected, result


if __name__ == "__main__":
    GUIDE = Path("docs/guides/ffi-and-interop.md").read_text().split("## Train and replace")[0]
    with tempfile.TemporaryDirectory() as directory:
        check(Path(directory), Path(sys.argv[1]).resolve())
    print("Published C and C++ examples passed." if sys.argv[2:] == ["--native-only"]
          else "Published C, C++, Python, NumPy and Arrow examples passed.")
