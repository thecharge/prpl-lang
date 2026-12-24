"""Validate as-of features, regularization, signed errors, local timestamps and output geometry."""
from datetime import datetime, timedelta, timezone
from io import BytesIO
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from xml.etree import ElementTree
from zoneinfo import ZoneInfo

import numpy as np
from PIL import Image
import pyarrow.parquet as pq

WORK = Path(sys.argv.pop(1)).resolve()
DATA = WORK / sys.argv.pop(1)
START = datetime(2024,12,1,tzinfo=ZoneInfo("America/New_York"))
ZONES = (132,138,161)


def truth(counts,horizon):
    actual, weekly, fitted, weights, days = [], [], [], [], []
    for day in range(21,62):
        issue = day*24
        target = issue+horizon-1
        times = np.arange(issue-336,issue)
        x = np.column_stack((np.ones(len(times)),counts[times-24]/100,counts[times-168]/100))
        matrix = np.vstack((x,[[0,1,0],[0,0,1]]))
        rhs = np.append(counts[times],[0,0])
        beta = np.linalg.lstsq(matrix,rhs,rcond=None)[0]
        if max(times[-1],target-24,target-168) >= issue:
            raise ValueError("future feature")
        actual.append(counts[target])
        weekly.append(counts[target-168])
        fitted.append(beta @ [1,counts[target-24]/100,counts[target-168]/100])
        weights.append(beta)
        days.append(START+timedelta(hours=target))
    return np.array(actual), np.array(weekly), np.array(fitted), weights, days


def run(path, zone, horizon, day="worst"):
    result = subprocess.check_output([WORK/"forecast",path,str(zone),str(horizon),str(day)],text=True)
    return dict(line.split(" ",1) for line in result.splitlines())


def table(report):
    return pq.read_table(BytesIO(bytes.fromhex(report["parquet"]))).to_pydict()


def source(rows, column):
    return np.array([int(line.split()[column]) for line in rows if line.startswith("hour ")])


class Forecast(unittest.TestCase):
    def check_chart(self, report, actual, fitted):
        root = ElementTree.fromstring(report["svg"])
        image = Image.open(BytesIO(bytes.fromhex(report["png"])))
        self.assertEqual(image.size,(800,400))
        groups = root.findall(".//{*}g[@class='plot']")
        self.assertEqual(len(groups),2)
        rect = root.find(".//{*}clipPath/{*}rect")
        x,y,w,h = (float(rect.get(k)) for k in ("x","y","width","height"))
        minimum, maximum = min(0,*fitted)-5, max(10,*actual,*fitted)+5
        for group,values,ink in zip(groups,[actual,fitted],[(18,105,148,255),(195,67,24,255)],strict=True):
            circles = group.findall("{*}circle")
            self.assertEqual(len(circles),41)
            for i,point in enumerate(circles):
                cx,cy = x+(i+1)*w/42,y+h*(maximum-values[i])/(maximum-minimum)
                self.assertAlmostEqual(float(point.get("cx")),cx,delta=0.00051)
                self.assertAlmostEqual(float(point.get("cy")),cy,delta=0.00051)
                self.assertAlmostEqual(float(point.get("data-y")),values[i],delta=1e-8)
                if values is actual and abs(actual[i]-fitted[i])*h/(maximum-minimum)<6:
                    continue
                region = image.crop((int(cx)-2,int(cy)-2,int(cx)+3,int(cy)+3))
                self.assertIn(ink,[color for _,color in region.getcolors()])

    def check_result(self, counts, zone, horizon):
        report = run(DATA,zone,horizon)
        actual,weekly,predicted,weights,times = truth(counts,horizon)
        rows = table(report)
        self.assertEqual(rows["zone"], [zone]*41)
        self.assertEqual(rows["horizon"], [horizon]*41)
        self.assertEqual(rows["pickup_local"], [d.strftime("%Y-%m-%d %H:%M -05:00") for d in times])
        self.assertEqual(rows["instant_ms"], [int(d.astimezone(timezone.utc).timestamp()*1000) for d in times])
        self.assertEqual(rows["weekly"], weekly.tolist())
        self.assertEqual(rows["observed"],actual.tolist())
        np.testing.assert_allclose(rows["ridge"],predicted,rtol=0,atol=1e-8)
        error = abs(actual-predicted)
        worst = int(np.argmax(error))
        fields = report["mae"].split()
        self.assertEqual(list(map(int,fields[:2])),[zone,horizon])
        self.assertAlmostEqual(float(fields[2]),np.mean(abs(actual-weekly)),delta=1e-9)
        self.assertAlmostEqual(float(fields[3]),np.mean(error),delta=1e-9)
        self.assertEqual(int(fields[4]),worst)
        trace,coeff = report["trace"].split(" [",1)
        self.assertEqual(int(trace.split()[0]),worst)
        np.testing.assert_allclose(json.loads("["+coeff),weights[worst],atol=1e-9,rtol=0)
        self.check_chart(report,actual,predicted)
        print(report["mae"],flush=True)

    def test_rolls(self):
        lines = DATA.read_text().splitlines()
        for col,zone in enumerate(ZONES,3):
            values = source(lines,col)
            for h in [1,6,24]:
                with self.subTest(zone=zone,h=h):
                    self.check_result(values,zone,h)

    def test_future(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work)/"changed"
            lines = DATA.read_text().splitlines()
            before = run(DATA,132,24,10)
            for i in range(1+744+1+24*2,len(lines)):
                fields = lines[i].split()
                fields[3] = "0"
                lines[i] = " ".join(fields)
            path.write_text("\n".join(lines)+"\n")
            after = run(path,132,24,10)
            self.assertEqual(before["trace"],after["trace"])
            old,new = table(before)["ridge"],table(after)["ridge"]
            self.assertEqual(old[:13],new[:13])
            self.assertNotEqual(old[13:],new[13:])

    def test_clock_transitions(self):
        with tempfile.TemporaryDirectory() as work:
            for stamp in (datetime(2025,3,9,2), datetime(2025,11,2,1)):
                with self.subTest(stamp=stamp):
                    path = Path(work)/"transition"
                    lines = DATA.read_text().splitlines()
                    hour = (stamp-datetime(1970,1,1)) // timedelta(hours=1)
                    lines[1] = f"hour {hour} 500 1 2 3"
                    path.write_text("\n".join(lines)+"\n")
                    result = subprocess.run([WORK/"forecast",path,"132","1","0"],text=True,capture_output=True)
                    self.assertNotEqual(result.returncode,0)
                    self.assertEqual(result.stdout,"")
                    self.assertIn("Ambiguous or skipped pickup hour",result.stderr)

    def test_week_and_gap(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work)/"week"
            lines = DATA.read_text().splitlines()
            for i,line in enumerate(lines):
                if line.startswith("hour "):
                    hour = int(line.split()[1])
                    lines[i] = f"hour {hour} 500 {(hour-481392)%168} 0 0"
            path.write_text("\n".join(lines)+"\n")
            result = table(run(path,132,6,0))
            self.assertEqual(result["observed"],result["weekly"])
            self.assertEqual(result["weekly"][:8],[5,29,53,77,101,125,149,5])
            lines[12] = "missing 481403"
            path.write_text("\n".join(lines)+"\n")
            bad = subprocess.run([WORK/"forecast",path,"132","6","0"],text=True,capture_output=True)
            self.assertNotEqual(bad.returncode,0)
            self.assertEqual(bad.stdout,"")
            self.assertIn("Missing pickup coverage",bad.stderr)


if __name__=="__main__":
    unittest.main()
