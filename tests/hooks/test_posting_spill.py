"""Keep the sorted reader's closing balances identical across external run sizes."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

CLI = Path(sys.argv.pop(1)).resolve()
WORKER = Path(sys.argv.pop(1)).resolve()
TRUTH = Path(sys.argv.pop(1)).resolve()
SOURCE = Path(__file__).resolve().parents[2]/"examples/finance_ledger/spill"
sys.path.insert(0, str(SOURCE))
from postings import generate, row


class Postings(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)

    def closing(self, size, seed):
        return subprocess.check_output([TRUTH,"0",str(size),str(seed),"mixed"])

    def test_runs(self):
        size = 19000
        expected, raw = self.work/"expected", self.work/"raw"
        expected.write_bytes(self.closing(size, 17))
        generate(raw, size, 17)
        programs = []
        for limit in (503, 8000, 25000):
            folder = self.work/str(limit)
            cmd = ["bash", SOURCE/"merge.sh", WORKER, raw, str(limit), str(size), expected, folder]
            timing = subprocess.check_output(cmd, timeout=20)
            self.assertRegex(timing, rb"^arithmetic_ns [1-9][0-9]*\n$")
            self.assertEqual(len(list(folder.glob("run-*"))), (size+limit-1)//limit)
            programs.append((folder/"ordered").read_bytes())
        self.assertEqual(programs, [b"".join(row(i,17).encode() for i in range(size))]*3)

    def test_corruption(self):
        path = self.work/"ordered"
        lines = [row(i,1729) for i in range(100)]
        for cmd in ([WORKER], [CLI,"run","--level","3","--vm",SOURCE/"main.prpl","--"]):
            for index, value in ((1, lines[0]), (99, ""), (80, "80|99|140|44\n"),
                                 (1,"1|1|0|0\n"), (2,"2|2|100|5\n"), (5,"5|5|-1|300\n"),
                                 (90,"90|2|100|4\n"),(94,"94|5|100|4\n"),(99,"99|80|0|0\n"),
                                 (3,"3|3|1000010001|2\n"), (4,"4|4|abc|1\n")):
                with self.subTest(worker=cmd[0], row=index, value=value):
                    path.write_text("".join([*lines[:index],value,*lines[index+1:]]))
                    result = subprocess.run([*cmd,path,"100"],capture_output=True,timeout=30)
                    self.assertNotEqual(result.returncode,0)
                    self.assertNotIn(b"arithmetic_ns",result.stdout)
            path.write_text("".join(lines))
            actual = subprocess.check_output([*cmd,path,"100"],timeout=30)
            self.assertEqual(actual.splitlines()[:-1],self.closing(100,1729).splitlines())

    def test_failed_comparison(self):
        ref, raw = self.work/"expected", self.work/"raw"
        ref.write_bytes(self.closing(100, 18))
        generate(raw, 100, 17)
        cmd = ["bash", SOURCE/"merge.sh",WORKER,raw,"25","100",ref,self.work/"mismatch"]
        result = subprocess.run(cmd,capture_output=True,timeout=30)
        self.assertNotEqual(result.returncode,0)
        self.assertNotIn(b"arithmetic_ns",result.stdout)
        self.assertNotEqual(subprocess.run([*cmd[:-1],self.work/"mismatch"],
                                           capture_output=True,timeout=30).returncode,0)


if __name__ == "__main__":
    unittest.main()
