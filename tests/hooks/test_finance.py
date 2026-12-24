"""Exercise invoice failures as processes. Never accept a partial balance."""
from copy import deepcopy
from decimal import Decimal, ROUND_HALF_UP, localcontext
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

CLI = Path(sys.argv.pop(1)).resolve()
ROOT = Path(__file__).resolve().parents[2] / "examples/finance_ledger"
INVOICES = json.loads((ROOT / "data/invoices.json").read_text())
FX = json.loads((ROOT / "data/ecb_fx_rates.json").read_text())


def exact(inv):
    def rounded(value):
        return value.quantize(Decimal("1e-12"), rounding=ROUND_HALF_UP)

    with localcontext() as ctx:
        ctx.prec = 70
        subtotal = sum(rounded(Decimal(item["qty"]) * Decimal(item["unit_price"]))
                       for item in inv["lines"])
        taxable = subtotal - rounded(subtotal * Decimal(inv["discount_rate"]))
        gross = taxable + rounded(taxable * Decimal(inv["vat_rate"]))
        return str(rounded(gross / Decimal(FX["rates"][inv["currency"]])))


class Finance(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.fx = self.root / "fx.json"
        self.rows = self.root / "rows.json"

    def run_case(self, args, invoices, rates, error=None):
        self.fx.write_text(json.dumps(rates))
        self.rows.write_text(json.dumps(invoices))
        env = dict(os.environ, FINANCE_FX_PATH=str(self.fx), FINANCE_INV_PATH=str(self.rows),
                   FINANCE_ROUNDS="1", PRPL_NO_CACHE="1", UBSAN_OPTIONS="halt_on_error=1")
        result = subprocess.run(args, cwd=ROOT, env=env, capture_output=True, text=True, timeout=60)
        if error is not None:
            self.assertEqual((result.returncode, result.stdout, result.stderr.strip()), (1, "", error))
            return
        self.assertEqual((result.returncode, result.stderr), (0, ""))
        doc = json.loads(result.stdout)
        expected = exact(invoices[0])
        self.assertEqual((doc["fixture_invoices"], doc["rounds"], doc["settled_invoices"]), (1, 1, 1))
        self.assertEqual((doc["debits_eur"], doc["credits_eur"]), (expected, expected))
        self.assertEqual(doc["variance_eur"], "0.000000000000")
        self.assertTrue(doc["trial_balance_ok"])

    def probe(self, args):
        at = INVOICES[1]["invoice_no"]
        for bad, message in [(None, "missing exchange rate for GBP"), ("0", "expected a positive rate for GBP"),
                             ("bad", "invalid rate for GBP")]:
            fx = deepcopy(FX)
            if bad is None:
                del fx["rates"]["GBP"]
            else:
                fx["rates"]["GBP"] = bad
            self.run_case(args, INVOICES, fx, f"{at} {message}")
        self.run_case(args, [INVOICES[1]], FX)
        for key, value, message in [("unit_price", "1.2.3", "invalid unit_price"),
                                     ("unit_price", None, "missing unit_price"),
                                     ("unit_price", 1.123, "expected decimal text for unit_price"),
                                     ("qty", "-1", "negative qty")]:
            rows = deepcopy(INVOICES)
            item = rows[1]["lines"][1]
            if value is None:
                del item[key]
            else:
                item[key] = value
            self.run_case(args, rows, FX, f"{at} line 2 {message}")
        for inv in INVOICES:
            self.run_case(args, [inv], FX)

    def test_vm(self):
        self.probe([CLI, "run", "--vm", "main.prpl"])

    def test_native(self):
        for flags in [[], ["--optimize", "--tree-shake"], ["--backend", "llvm"]]:
            path = self.root / "ledger"
            subprocess.run([CLI, "build", *flags, "main.prpl", "-o", path], cwd=ROOT, check=True)
            self.probe([path])

    def test_sanitized(self):
        path = self.root / "ledger"
        source = self.root / "main.c"
        subprocess.run([CLI, "build", "--emit-c", "main.prpl", "-o", source], cwd=ROOT, check=True)
        subprocess.run(["gcc", "-O1", "-fno-omit-frame-pointer", "-fsanitize=address,undefined",
                        "-no-pie", source, "-lm", "-pthread", "-o", path], check=True)
        self.probe([path])


if __name__ == "__main__":
    unittest.main()
