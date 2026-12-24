"""Cross-engine scene checks against hand-computed geometry and parsed markup."""
from io import BytesIO
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from xml.etree import ElementTree

from PIL import Image

CLI = Path(sys.argv.pop(1)).resolve()
FIXTURES = Path("tests/language").resolve()
CHART = FIXTURES / "plot.prpl"
LESSON = FIXTURES / "modules/plot.prpl"
BROWSER = Path("web/test_plot.mjs").resolve()
CASES = json.loads(CHART.with_suffix(".json").read_text())
ENGINES = (["--vm"], [], ["--optimize"], ["--backend", "llvm"])


def svg(markup):
    root = ElementTree.fromstring(markup)
    for node in root.iter():
        node.tag = node.tag.split("}")[-1]
    return root


def coords(node, *keys):
    return tuple(float(node.get(k)) for k in keys)


class Plot(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.case = self.root / "case.prpl"

    def invoke(self, *args):
        return subprocess.run(args, cwd=self.root, text=True, capture_output=True, timeout=150,
                              env=dict(os.environ, PRPL_NO_CACHE="1", UBSAN_OPTIONS="halt_on_error=1"))

    def good(self, *args):
        result = self.invoke(*args)
        self.assertEqual((result.returncode, result.stderr), (0, ""), result.stderr[:480])
        return result.stdout.splitlines()

    def compare(self, lines):
        self.assertEqual(lines[0], "200 100 0 3")
        grid = svg(lines[1])
        self.assertEqual([p.get("data-panel") for p in grid.findall("g")], list("0123"))
        self.assertEqual([coords(n, "x", "y", "width", "height") for n in grid.findall(".//clipPath/rect")],
                         [(0, 0, 100, 50), (100, 0, 100, 50), (0, 50, 100, 50), (100, 50, 100, 50)])
        clipped = svg(lines[2])
        self.assertEqual(coords(clipped.find(".//clipPath/rect"), "x", "y", "width", "height"), (50, 0, 100, 100))
        self.assertEqual(coords(clipped.find(".//line"), "x1", "y1", "x2", "y2"), (-50, 50, 250, 50))
        self.assertIsNotNone(clipped.find(".//g[@clip-path='url(#view0)']"))
        note = svg(lines[3]).find(".//text")
        self.assertEqual((note.text, coords(note, "x", "y")), ('A < B & "C"', (20, 70)))
        self.assertTrue(lines[4].startswith("text [2.0, 3.0, "))
        centers = svg(lines[5]).findall(".//circle")
        self.assertEqual([(coords(n, "cx", "cy"), n.get("fill")) for n in centers],
                         [((0, 50), "#ff0000"), ((100, 50), "#0000ff")])
        self.compare_marks(lines[6:9])
        self.compare_labels(svg(lines[9]))
        self.compare_statistics(lines[13:20])
        self.assertEqual(lines[20], "2 2 24")
        panels = svg(lines[21]).findall("g")
        self.assertEqual([p.get("aria-label").strip() for p in panels], ["b b", "a b", "b a", "a a"])
        self.assertEqual([[coords(n, "data-x", "data-y") for n in p.findall(".//circle")] for p in panels],
                         [[(4,4),(6,6)],[(1,4),(3,6)],[(4,1),(6,3)],[(1,1),(2,2),(3,3)]])
        self.compare_png(lines[22:])
        self.assertEqual(lines[10:13], ["30.0 3.0", "0.0 50.0 100.0", "10.0"])

    def compare_png(self, lines):
        self.assertEqual(len(lines), 12)
        images = []
        for encoded in lines:
            raw = bytes.fromhex(encoded)
            with Image.open(BytesIO(raw)) as image:
                self.assertEqual((image.format, image.mode), ("PNG", "RGBA"))
                image.verify()
            with Image.open(BytesIO(raw)) as image:
                images.append(image.copy())
        solid, clip, points, bars, band, heat, layout, hist, box, contour, error, matrix = images
        self.assertEqual(solid.tobytes(), bytes([239,35,125,255]) * 100)
        red, blue, white = (255,0,0,255), (0,0,255,255), (255,255,255,255)
        self.assertEqual(clip.size, (200, 100))
        self.assertEqual([clip.getpixel((x, 50)) for x in range(200)], [white]*50+[red]*100+[white]*50)
        self.assertEqual(clip.getpixel((100, 49)), white)
        self.assertEqual([points.getpixel(pos) for pos in [(10,80),(10,90),(30,70)]], [blue,red,white])
        self.assertEqual([bars.getpixel(pos) for pos in [(20,60),(70,30)]], [(0,255,255,255)]*2)
        self.assertEqual(bars.getpixel((20,40)), white)
        self.assertEqual([band.getpixel((x,94)) for x in [15,30,45]], [(51,68,85,255),white,(51,68,85,255)])
        for x,y,color in [(0,0,blue),(72,0,(128,0,127,255)),(0,50,red),(72,50,blue)]:
            region = heat.crop((x,y,x+72,y+50))
            self.assertEqual(region.getcolors(), [(3600,color)])
        self.assertEqual(layout.size, (1000,400))
        self.assertIn((22,41,58,255), [color for _,color in layout.getcolors()])
        self.assertIn((7500,(30,42,165,255)), hist.getcolors())
        self.assertEqual(box.getpixel((50,0)), (0,0,0,255))
        self.assertEqual(contour.crop((50,0,51,100)).getcolors(), [(100,(17,17,17,255))])
        self.assertEqual(error.crop((20,60,21,81)).getcolors(), [(21,(17,34,51,255))])
        self.assertEqual(matrix.size, (600,600))
        self.assertIn((96,(24,87,190,255)), matrix.getcolors())

    def compare_statistics(self, figures):
        hist, box, band, image, vertical, tie, saddle = map(svg, figures)
        self.assertEqual([int(g.get("data-count")) for g in hist.findall(".//g[@data-count]")], [1, 2])
        self.assertEqual([coords(n, "x", "height") for n in hist.findall(".//g[@data-count]/rect")],
                         [(0, 50), (50, 100)])
        self.assertEqual(coords(box.find(".//line"), "y1", "y2"), (100, 97))
        self.assertEqual(coords(box.find(".//g[@class='boxplot']/rect"), "y", "height"), (97, 2))
        self.assertEqual([coords(n, "data-y") for n in box.findall(".//circle")], [(100,)])
        bands = [g.get("points").strip().split() for g in band.findall(".//polygon")]
        self.assertEqual([[float(p.split(",")[0]) for p in points] for points in bands],
                         [[10, 20, 20, 10], [40, 50, 50, 40]])
        pixels = image.findall(".//g[@class='imshow']/rect")
        self.assertEqual([coords(n, "x", "y") for n in pixels], [(0, 0), (72, 0), (0, 50), (72, 50)])
        self.assertEqual([n.get("fill") for n in pixels], ["#0000ff", "#80007f", "#ff0000", "#0000ff"])
        ramp = image.findall(".//g[@class='colorbar']/rect")
        self.assertEqual([ramp[0].get("fill"), ramp[-1].get("fill")], ["#ff0000", "#0000ff"])
        self.assertEqual([float(n.text) for n in image.findall(".//text")], [9, 1])
        for chart, expected in [(vertical, [(50, 0, 50, 100)]),
                                (tie, [(50, 0, 100, 50), (50, 100, 0, 50)]),
                                (saddle, [(100, 66.667, 66.667, 100), (0, 33.333, 33.333, 0)])]:
            self.assertEqual([coords(n, "x1", "y1", "x2", "y2") for n in chart.findall(".//line")], expected)

    def compare_marks(self, figures):
        chart, bars, errors = map(svg, figures)
        self.assertEqual([n.text for n in chart.findall(".//text[@class='legend']")], ["A", "B"])
        self.assertEqual([n.get("fill") for n in chart.findall(".//circle[@class='key']")],
                         ["#ff0000", "#0000ff"])
        group = chart.find(".//g[@class='plot']")
        self.assertEqual(group.get("aria-label"), "A")
        self.assertEqual([coords(n, "x1", "y1", "x2", "y2") for n in group.findall("line")],
                         [(10, 90, 20, 80), (40, 60, 50, 50)])
        self.assertEqual([coords(n, "data-x", "data-y") for n in group.findall("circle")],
                         [(1, 1), (2, 2), (4, 4), (5, 5)])
        self.assertEqual([coords(n, "y", "height") for n in bars.findall(".//g[@class='bar']/rect")],
                         [(50, 20), (20, 30)])
        self.assertEqual(coords(errors.find(".//line"), "x1", "y1", "x2", "y2"), (20, 80, 20, 60))

    def compare_labels(self, chart):
        panel = chart.find("g")
        self.assertEqual(panel.get("aria-label"), "Sofia Time (s) Height (m)")
        self.assertEqual([n.text for n in panel.findall("text[@class='title']")], ["Sofia"])
        self.assertEqual([n.text for n in panel.findall("text[@class='xticks']")], ["A", "C"])
        self.assertEqual([n.text for n in panel.findall("text[@class='yticks']")], ["едно", "две"])
        self.assertIn("rotate(-90 ", panel.find("text[@class='ylabel']").get("transform"))

    def test_engines(self):
        expected = self.good(CLI, "run", "--vm", CHART)
        self.compare(expected)
        for engine in ENGINES[1:]:
            self.assertEqual(self.good(CLI, "run", *engine, CHART), expected)

    def test_chromium(self):
        outputs = []
        for i, engine in enumerate(ENGINES):
            path = self.root / f"chart-{i}.html"
            path.write_text("\n".join(self.good(CLI, "run", *engine, FIXTURES / "plot_view.prpl")))
            outputs.append(path)
        browser = self.good("node", BROWSER, *outputs)
        self.compare(browser)
        self.assertEqual(browser[22:], self.good(CLI, "run", "--vm", CHART)[22:])

    def test_sanitized(self):
        self.good(CLI, "build", "--level", "2", "--emit-c", CHART, "-o", "main.c")
        self.good("gcc", "-O1", "-fno-omit-frame-pointer", "-fsanitize=address,undefined",
                  "-no-pie", "main.c", "-lm", "-pthread", "-o", "main")
        self.compare(self.good("./main"))

    def test_repair_vm(self):
        self.repair(["--vm"])

    def test_repair_c11(self):
        self.repair([])

    def test_repair_optimized(self):
        self.repair(["--optimize"])

    def test_repair_llvm(self):
        self.repair(["--backend", "llvm"])

    def repair(self, engine):
        for code, expressions in CASES["errors"].items():
            for expr in expressions:
                with self.subTest(engine=engine, expr=expr):
                    self.case.write_text(CASES["prefix"] + "print(" + expr + ")\n")
                    result = self.invoke(CLI, "run", *engine, self.case)
                    self.assertRegex(result.stderr, code + ".*line 4")
                    self.assertEqual((result.returncode, result.stdout), (3 if code == "E005" else 2, ""))
        self.assertEqual(self.good(CLI, "run", *engine, LESSON), ["800 400 2 true", "30.0 3.0", "50.0", "true true true true", "2 2 true", "137 80 78 71"])

    def test_host_only(self):
        obj = self.root / "plot.o"
        result = self.invoke(CLI, "build", "--mcu", "esp32c61", LESSON, "-o", obj)
        self.assertIn("E015", result.stderr)
        self.assertIn("std/plot", result.stderr)
        self.assertFalse(obj.exists())
        self.case.write_text("use `std/plot` as p\n@gpu\nfn bad(x: float): float {\n"
                             "return p.linear_scale(x,0.0,2.0,0.0,1.0,false)\n}\n")
        result = self.invoke(CLI, "check", "--level", "3", self.case)
        self.assertIn("E022", result.stderr)
        self.case.write_text("@gpu\nfn good(x: float): float { return x * x }\n")
        self.good(CLI, "check", "--level", "3", self.case)


if __name__ == "__main__":
    unittest.main()
