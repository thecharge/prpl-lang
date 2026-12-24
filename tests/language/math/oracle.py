"""Regenerate scalar fixtures with MPFR directed bounds, independent of the runtimes."""

from pathlib import Path
import math
import operator
import struct
import sys
import gmpy2 as g


ROOT = Path(__file__).parent
UNARY = {
    "abs": -0., "floor": -1.25, "ceil": -1.25, "trunc": -1.75, "round_even": 2.5,
    "sqrt": 9., "cbrt": -8., "exp": 0., "expm1": 2.**-45, "exp2": 3.,
    "log": 1., "log1p": -2.**-45, "log2": 8., "log10": 100., "sin": -0.,
    "cos": 0., "tan": 0., "asin": 1., "acos": -1., "atan": 1., "sinh": -0.,
    "cosh": 0., "tanh": math.inf, "asinh": 0., "acosh": 1., "atanh": 0.,
    "erf": 0., "erfc": 1., "gamma": 5., "lgamma": 2., "frexp": 6.,
}
MULTI = {"copysign": (1., -0.), "hypot": (3., 4.), "fma": (2., 3., 4.), "pow": (2., -3.),
         "atan2": (1., 0.), "nextafter": (0., 1.), "ldexp": (.75, 3.)}
EXACT = {"abs", "copysign", "floor", "ceil", "trunc", "round_even", "sqrt", "fma",
         "nextafter", "ldexp", "frexp"}


def bits(number, width):
    return struct.pack(">f" if width == 32 else ">d", float(number)).hex()


def binary(number, width):
    return struct.unpack(">f" if width == 32 else ">d", bytes.fromhex(bits(number, width)))[0]


def compute(name, xs):
    x = xs[0]
    if name == "frexp":
        exponent, fraction = g.frexp(x)
        return fraction, exponent
    if name == "round_even":
        with g.context(g.get_context(), round=g.RoundToNearest):
            result = g.rint(x)
    elif name == "lgamma":
        result = g.lgamma(x)[0]
    elif name == "ldexp":
        result = g.mul_2exp(x, int(xs[1]))
    elif name == "nextafter":
        result = g.next_toward(*xs)
    else:
        lookup = {"abs": abs, "copysign": g.copy_sign, "pow": operator.pow}
        result = (lookup[name] if name in lookup else getattr(g, name))(*xs)
    if name in {"ceil", "floor", "trunc", "round_even"} and result == 0:
        result = g.copy_sign(g.mpfr(0), x)
    return result, 0


def rounded(value, width):
    with g.context(g.ieee(width)):
        return bits(+g.mpfr(value), width)


def resolve(bounds, width):
    a, b = bounds
    if a == b:
        return a
    if a[1] == b[1] and all(
            math.isnan(struct.unpack(">f" if width == 32 else ">d", bytes.fromhex(v))[0])
            for v, _ in bounds):
        return a
    raise ArithmeticError(f"Inconclusive endpoints {a} {b}")


def reference(name, values, width):
    inputs = [binary(x, width) for x in values]
    if name == "nextafter":
        # MPFR may step down from infinity using its global exponent maximum.
        # In a fixed IEEE format the adjacent finite value has all fraction bits set.
        if math.isinf(inputs[0]) and math.isfinite(inputs[1]):
            return f"{int(bits(inputs[0], width), 16) - 1:0{width // 4}x}", 0
        with g.context(g.ieee(width)):
            result, _ = compute(name, list(map(g.mpfr, inputs)))
            return bits(result, width), 0
    bounds = []
    for mode in (g.RoundDown, g.RoundUp):
        with g.context(precision=256, round=mode):
            result, e = compute(name, list(map(g.mpfr, inputs)))
            bounds.append((rounded(result, width), e))
    return resolve(bounds, width)


def samples(name, width):
    yield (UNARY[name],) if name in UNARY else MULTI[name]
    extra = {key: tail[1:] for key, tail in MULTI.items()}
    for value in (0., -0., 2.**(-149 if width == 32 else -1074), .5, 1.25, -1.25,
                  math.inf, -math.inf, math.nan):
        yield (value, *extra.get(name, ()))
    if name == "fma":
        delta = 2.**(-13 if width == 32 else -27)
        yield 1.+delta, 1.-delta, -1.
    if name in ("sin", "cos", "tan"):
        with g.context(precision=256):
            for power in (16, 54, 100):
                center = binary((2**power + 1) * g.const_pi() / 2, width)
                with g.context(g.ieee(width)):
                    yield (float(g.next_below(g.mpfr(center))),)
                    yield (center,)
                    yield (float(g.next_above(g.mpfr(center))),)


def generate():
    lines = []
    for width in (32, 64):
        for name in sorted(UNARY.keys() | MULTI.keys()):
            for values in samples(name, width):
                result, exponent = reference(name, values, width)
                args = [bits(x, width) for x in values]
                lines.append(" ".join([name, str(width), str(0 if name in EXACT else 2),
                                       result, str(exponent), *args]))
    return "\n".join(lines) + "\n"


if __name__ == "__main__":
    try:
        resolve([("3f800000", 0), ("3f800001", 0)], 32)
    except ArithmeticError:
        pass
    else:
        raise AssertionError("Inconclusive bounds must fail")
    path = ROOT / "scalar.txt"
    data = generate()
    if "--write" in sys.argv:
        path.write_text(data)
    if path.read_text() != data:
        raise ValueError("Scalar reference drift")
    print(g.version(), g.mpfr_version(), len(data.splitlines()), "scalar vectors")
