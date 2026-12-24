"""Exercise the selection rule independently of the host's available instructions."""
from itertools import product
import math
import unittest

from paired import compare, eligible, LAYOUTS, parse


def rows():
    names = ("scalar", "dispatch", "compiler")
    for (n, pos), r in product(LAYOUTS, range(10)):
        for i, key in enumerate(names if r % 2 else names[::-1]):
            ns = {"compiler": 110, "scalar": 150, "dispatch": 100}[key]
            yield f"{n} {pos} {r} {i} {key} {8000000//n} 66 {ns}"
    yield "peak 1024"


class Threshold(unittest.TestCase):
    def test_slow_cell_blocks_selected_range(self):
        cells = parse("\n".join(rows()))["cells"]
        self.assertTrue(eligible(cells, "dispatch", LAYOUTS))
        self.assertFalse(eligible(cells, "scalar", LAYOUTS))
        cells[-1]["ns"]["dispatch"] = [140] * 10
        self.assertFalse(eligible(cells, "dispatch", LAYOUTS))
        self.assertTrue(eligible(cells, "dispatch", LAYOUTS[:-1]))

    def test_confidence(self):
        times = {"reference": [110]*10, "new": [100]*9+[250]}
        self.assertTrue(compare(times, "new")["passed"])
        times["new"][0] = 110
        self.assertFalse(compare(times, "new")["passed"])
        times["new"] = [101]*10
        self.assertFalse(compare(times, "new")["passed"])

    def test_incomplete_and_duplicate(self):
        data = list(rows())
        for wrong in [data[1:], [data[1]]+data[1:], [data[0].replace(" 66 ", " 67 ")]+data[1:]]:
            with self.assertRaises(ValueError):
                parse("\n".join(wrong))
        cells = parse("\n".join(data))["cells"]
        for chosen in ([], [LAYOUTS[0]]*2):
            with self.assertRaises(ValueError):
                eligible(cells, "dispatch", chosen)

    def test_invalid_time(self):
        for value in (0, -1, math.nan, math.inf):
            with self.assertRaises(ValueError):
                compare({"reference": [110]*10, "new": [value]+[100]*9}, "new")


if __name__ == "__main__":
    unittest.main()
