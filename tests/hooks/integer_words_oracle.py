"""Independent whole-number results for the native limb boundary tests."""
from pathlib import Path
import random
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def samples(width, sign):
    low = -(1 << (width - 1)) if sign else 0
    high = (1 << (width - sign)) - 1
    values = {low, low + 1, high - 1, high, -1 if sign else 0}
    for size in range(0, width + 1, 32):
        for delta in (-1, 0, 1):
            values.add(size + delta)
            values.add((1 << size) + delta)
            values.add(-((1 << size) + delta))
    valid = sorted(x for x in values if low <= x <= high)
    for x in valid:
        for y in valid:
            yield x, y
    randoms = random.Random(1470 + width + sign)
    for _ in range(250):
        x = randoms.randint(low, high)
        y = randoms.randint(low, high)
        yield x, y
        yield x, randoms.randrange(width)
        yield x >> (width // 2), y >> (width // 2)


def divisions(a, b):
    if b == 0:
        return None, None
    absolute = abs(a) // abs(b)
    quotient = -absolute if (a < 0) != (b < 0) else absolute
    return quotient, a - quotient * b


def power(a, b, width):
    if b < 0:
        return None
    if b <= width or a in (0, 1, -1):
        return pow(a, b)
    return None


def answers(width, sign, a, b):
    modulus = 1 << width
    low = -(modulus // 2) if sign else 0
    high = low + modulus - 1

    def pattern(value):
        return (value - low) % modulus + low

    def checked(value):
        return value if value is not None and low <= value <= high else "!"

    yield (a > b) - (a < b)
    yield a % (1 << 64)
    yield a
    yield pattern(~a)
    yield pattern(a & b)
    yield pattern(a | b)
    yield pattern(a ^ b)
    if 0 <= b < width:
        yield pattern(a << b)
        yield a >> b
        yield pattern((a % modulus) >> b)
    else:
        yield from ("!", "!", "!")
    for value in (a + b, a - b, a * b, *divisions(a, b), power(a, b, width)):
        yield checked(value)


def words(value, width):
    return " ".join(f"{(value >> offset) & 0xFFFF_FFFF:x}" for offset in range(0, width, 32))


def check(case):
    probes = []
    queries = []
    for width in (64, 128, 256):
        for sign in (0, 1):
            for x, y in samples(width, sign):
                probes.append((width, sign, x, y))
                queries.append(f"{width} {sign} {words(x, width)} {words(y, width)}\n")
    with tempfile.TemporaryDirectory() as work:
        result = subprocess.run(
            ["bash", ROOT / "scripts/run_c11_sanitizer.sh", "address,undefined",
             Path(work) / "words", "-Wconversion", "-pedantic-errors", "-fno-pie", "-no-pie",
             Path(__file__).with_suffix(".c")],
            cwd=work, input="".join(queries), text=True, capture_output=True, timeout=120)
    case.assertEqual(result.returncode, 0, result.stderr[:2000])
    case.assertEqual(result.stderr, "")
    rows = result.stdout.splitlines()
    case.assertEqual(len(rows), len(probes))
    for probe, row in zip(probes, rows, strict=True):
        expected = " ".join(str(value) for value in answers(*probe))
        case.assertEqual(row, expected, probe)
    return len(probes)
