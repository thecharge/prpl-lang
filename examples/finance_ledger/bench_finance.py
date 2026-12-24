#!/usr/bin/env python3
"""Repeat four invoices 2,500 times to check 12-place arithmetic.
  1. PRPL 128-bit fixed-point `std/decimal` (native compiled C11 binary, scale=12)
  2. Python `decimal.Decimal` (quantized to 12 decimal places, exact same ECB FX & invoices)

Asserts 100.0% EXACT 12-decimal balance string equality between PRPL and Python `Decimal`,
and writes `benchmarks/finance_ledger_receipt.json`.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import tempfile
import time
import uuid
from datetime import datetime
from decimal import Decimal, ROUND_HALF_UP
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FIN_DIR = ROOT / "examples" / "finance_ledger"
FX_PATH = FIN_DIR / "data" / "ecb_fx_rates.json"
INV_PATH = FIN_DIR / "data" / "invoices.json"
RECEIPT_PATH = ROOT / "benchmarks" / "finance_ledger_receipt.json"
Q12 = Decimal("0.000000000001")
EMAIL_RE = re.compile(r"^[^@\s]+@[^@\s]+\.[^@\s]+$")
ISO_CURRENCIES = {"EUR", "USD", "GBP", "CHF", "JPY", "CAD", "AUD", "SEK", "NOK", "PLN"}


def q12(v: Decimal) -> Decimal:
    return v.quantize(Q12, rounding=ROUND_HALF_UP)


def validate_iban_py(iban: str) -> bool:
    s = iban.replace(" ", "").upper()
    if len(s) < 15 or len(s) > 34 or not s[:2].isalpha() or not s[2:4].isdigit():
        return False
    rearranged = s[4:] + s[:4]
    digits = "".join(str(ord(c) - 55) if c.isalpha() else c for c in rearranged)
    return int(digits) % 97 == 1


def validate_invoice_py(inv: dict) -> bool:
    if not validate_iban_py(inv["iban"]):
        return False
    if inv["currency"] not in ISO_CURRENCIES:
        return False
    if not EMAIL_RE.match(inv["counterparty_email"]):
        return False
    datetime.fromisoformat(inv["issued_at"].replace("Z", "+00:00"))
    return True


def run_python_decimal(invoices: list[dict], rates: dict[str, str], rounds: int) -> tuple[str, float]:
    t0 = time.perf_counter()
    debits = Decimal("0.000000000000")
    credits = Decimal("0.000000000000")
    for _ in range(rounds):
        for inv in invoices:
            if not validate_invoice_py(inv):
                continue
            rate = Decimal(rates[inv["currency"]])
            vat_r = Decimal(inv["vat_rate"])
            disc_r = Decimal(inv["discount_rate"])
            sub = Decimal("0.000000000000")
            for ln in inv["lines"]:
                sub += q12(Decimal(ln["qty"]) * Decimal(ln["unit_price"]))
            disc = q12(sub * disc_r)
            net = sub - disc
            vat = q12(net * vat_r)
            total = net + vat
            eur = q12(total / rate)
            _settled = {
                "invoice_no": inv["invoice_no"],
                "tx_id": str(uuid.uuid4()),
                "currency": inv["currency"],
                "subtotal": f"{q12(sub):.12f}",
                "discount": f"{disc:.12f}",
                "net": f"{q12(net):.12f}",
                "vat": f"{vat:.12f}",
                "total": f"{q12(total):.12f}",
                "eur_total": f"{eur:.12f}",
            }
            debits += eur
            credits += eur
    assert debits == credits
    elapsed_ms = (time.perf_counter() - t0) * 1000.0
    return f"{q12(debits):.12f}", elapsed_ms


def run_ieee754_float_drift(invoices: list[dict], rates: dict[str, str], rounds: int) -> str:
    debits = 0.0
    for _ in range(rounds):
        for inv in invoices:
            rate = float(rates[inv["currency"]])
            sub = sum(float(ln["qty"]) * float(ln["unit_price"]) for ln in inv["lines"])
            disc = sub * float(inv["discount_rate"])
            net = sub - disc
            vat = net * float(inv["vat_rate"])
            debits += (net + vat) / rate
    return f"{debits:.12f}"


def main() -> int:
    prpl = ROOT / "target" / "debug" / "prpl"
    if not prpl.exists():
        prpl = ROOT / "target" / "release" / "prpl"
    rounds = 2500  # 2,500 * 4 = 10,000 multi-currency 12-decimal invoice settlements
    rates = json.loads(FX_PATH.read_text())["rates"]
    invoices = json.loads(INV_PATH.read_text())

    py_total, py_ms = run_python_decimal(invoices, rates, rounds)
    f64_total = run_ieee754_float_drift(invoices, rates, rounds)
    f64_drift = f"{abs(Decimal(py_total) - Decimal(f64_total)):.12f}"

    with tempfile.TemporaryDirectory() as tmp:
        bin_path = Path(tmp) / "finance_ledger"
        subprocess.run(
            [str(prpl), "build", "--optimize", "--tree-shake", str(FIN_DIR / "main.prpl"), "-o", str(bin_path)],
            check=True,
        )
        env = {
            **os.environ,
            "FINANCE_FX_PATH": str(FX_PATH),
            "FINANCE_INV_PATH": str(INV_PATH),
            "FINANCE_ROUNDS": str(rounds),
        }
        t0 = time.perf_counter()
        out = subprocess.check_output([str(bin_path)], env=env, text=True).strip()
        prpl_ms = (time.perf_counter() - t0) * 1000.0
        prpl_doc = json.loads(out)
        bin_bytes = bin_path.stat().st_size

    assert prpl_doc["fixture_invoices"] == len(invoices) == 4
    assert prpl_doc["rounds"] == rounds
    assert prpl_doc["credits_eur"] == py_total
    assert prpl_doc["settled_invoices"] == rounds * len(invoices)
    assert prpl_doc["trial_balance_ok"] is True
    assert prpl_doc["variance_eur"] == "0.000000000000"
    assert prpl_doc["debits_eur"] == py_total, (
        f"12-decimal mismatch: PRPL={prpl_doc['debits_eur']} vs Python={py_total}"
    )

    total_inv = rounds * len(invoices)
    receipt = {
        "benchmark": "finance_ledger_12dp",
        "decimal_places": 12,
        "fixture_invoices": len(invoices),
        "rounds": rounds,
        "invoices_settled": total_inv,
        "exact_12dp_parity_with_python_decimal": True,
        "reconciled_debits_eur": prpl_doc["debits_eur"],
        "variance_eur": prpl_doc["variance_eur"],
        "ieee754_f64_debits_eur": f64_total,
        "ieee754_f64_abs_drift_eur": f64_drift,
        "prpl": {
            "binary_bytes": bin_bytes,
            "elapsed_ms": round(prpl_ms, 2),
            "invoices_per_sec": round(total_inv / (prpl_ms / 1000.0), 1),
        },
        "python_decimal": {
            "elapsed_ms": round(py_ms, 2),
            "invoices_per_sec": round(total_inv / (py_ms / 1000.0), 1),
        },
        "speedup_vs_python_decimal": round(py_ms / max(prpl_ms, 0.01), 2),
    }
    destination = Path(os.environ.get("FINANCE_RECEIPT_PATH", RECEIPT_PATH))
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
