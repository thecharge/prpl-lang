"""Run checked-addition controls against the original scalar and vector functions."""
import argparse
from pathlib import Path
import tempfile

from capture import run
from instrument import read_lab


def replay(work, source):
    includes = source[:source.index("static double now")]
    functions = source[source.index("/* c[i]"):source.index("int main(")]
    (work / "checked_add.h").write_text(includes + functions)
    control = Path(__file__).with_name("restart.c").resolve()
    for flags in ([], ["-fsanitize=address,undefined", "-fno-sanitize-recover=all",
                        "-fno-omit-frame-pointer", "-no-pie"]):
        binary = work / "compare"
        run(["gcc", "-O2", "-Wall", "-Werror", "-mavx2", *flags, "-I", work,
             control, "-o", binary], work)
        outcome = run([binary], work)
        if outcome != "144 checked replay cases\n":
            raise ValueError(outcome)
        print(flags, outcome.strip())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lab", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        replay(Path(work), read_lab(args.lab)["speculate.c"])
