"""Generate the performance section only from the reviewed generator and matching samples."""
import csv
from hashlib import sha256
import json
from pathlib import Path
import shutil
from zipfile import ZipFile, ZipInfo
from statistics import median

RECEIPT = "7a78e5269df1463592263e2c090d6703db48e8a017a98b5e8ed11e9f4c5ac550"
FILES = ("runs.json", "pairs.csv", "batches.csv")
LIMITS = (64,128,256)


def verified(root):
    folder = root/"benchmarks/ledger_scale"
    raw = (folder/"runs.json").read_bytes()
    if sha256(raw).hexdigest() != RECEIPT:
        raise ValueError("unreviewed ledger result digest")
    report = json.loads(raw)
    for name in FILES[1:]:
        if sha256((folder/name).read_bytes()).hexdigest() != report["files"][name]:
            raise ValueError("ledger sample digest mismatch")
    program = (root/"examples/finance_ledger/scale/main.prpl").read_bytes()
    jobs = report["jobs"]
    if any(job["generator"] != sha256(program).hexdigest() for job in jobs.values()):
        raise ValueError("ledger input generator digest mismatch")
    with (folder/"pairs.csv").open(newline="") as file:
        trials = list(csv.DictReader(file))
    reference = jobs["mixed1000000-64"]
    for row in trials:
        if row["sha256"] != reference["sha256"] or any(
            row[k] != str(reference[k]) for k in ("seed","mode","events")
        ):
            raise ValueError("different ledger input or closing journal")
    return jobs, trials


def copy_results(root: Path, destination: Path):
    target = destination/"benchmarks/ledger_scale"
    target.mkdir(exist_ok=True,parents=True)
    for name in FILES:
        shutil.copy2(root/"benchmarks/ledger_scale"/name, target/name)
    source = Path("examples/finance_ledger/scale")
    with ZipFile(target.parent/"ledger_scale.zip", "w") as archive:
        for name in ("main.prpl","pkg.toml","truth.c","run.py","restart.py","compare.py"):
            entry = ZipInfo((source/name).as_posix())
            entry.create_system = 3
            entry.external_attr = 0o100644 << 16
            archive.writestr(entry, (root/source/name).read_bytes())


def strip(limit, samples):
    dots = []
    summaries = []
    fastest = min(samples, key=lambda row:int(row["elapsed_ns"]))
    for y,worker,color,label in [(9,"default","--c-blue","Default"),(25,"scale","--c-accent","Optimized")]:
        subset = [r for r in samples if r["worker"] == worker]
        values = [int(r["elapsed_ns"])/1e6 for r in subset]
        for row,ms in zip(subset,values,strict=True):
            x = 4+(ms-100)*4
            dots.append(f'<circle cx="{x:.2f}" cy="{y}" r="3" fill="var({color})">'
                        f'<title>{label}, pair {row["pair"]}, {ms:.2f} ms</title></circle>')
        summaries.append(f'<span>{median(values):.1f}</span>')
    best = int(fastest["elapsed_ns"])/1e6
    return f"""\
    <div class="ledger-run"><strong>{limit} MiB</strong>
    <svg viewBox="0 0 328 34" role="img" aria-label="Ten pairs under {limit} MiB">
      <path d="M4 9H324 M4 25H324" stroke="currentColor" opacity=".22"/>
      <path d="M4 0V34 M84 0V34 M164 0V34 M244 0V34 M324 0V34" stroke="currentColor" opacity=".13"/>
      {''.join(dots)}
    </svg>
    <div class="ledger-mid">{''.join(summaries)}</div>
    <div class="ledger-fast"><b>{best:.1f} ms</b><small>{int(fastest["rss_kib"]):,} KiB RSS</small></div>
    </div>"""


def money(cents):
    sign = "−" if cents < 0 else ""
    return f"{sign}{abs(cents)//100:,}.{abs(cents)%100:02d}"


def trace(one):
    # ID 0 is an unrevised payment to account zero. Inject a swap in the view only.
    gross = 100+one["seed"]%99991
    fee = 1+gross%97
    cash = gross-fee
    names = ("Cash","Fee expense","Receivable")
    rows = []
    for name,expected,actual,closing in zip(names,(cash,fee,-gross),(fee,cash,-gross),one["expected"][5:8],strict=True):
        cells = zip(("Verified close","Payment 0","Swapped","Difference"),
                    (closing,expected,actual,actual-expected),strict=True)
        body = "".join(f'<td data-field="{label}">{money(value)}</td>' for label,value in cells)
        rows.append(f'<tr><th scope="row">{name}</th>{body}</tr>')
    return f"""\
    <details class="bench-disclosure"><summary>Trace a {money(cash-fee)} EUR cash shortfall to payment 0</summary>
      <p>This exercise swaps cash and expense on one payment in a copy of the results.
      In account 0, payment 0 used seed {one["seed"]} and charged {money(gross)} EUR.
      Its fee was {money(fee)} EUR. The last column shows how the swap changes each closing balance.</p>
      <div class="table-scroll" tabindex="0" role="region" aria-label="Posting comparison">
        <table><caption>Account 0 in EUR · simulated posting error</caption>
        <thead><tr><th>Balance</th><th>Verified close</th><th>Payment 0</th><th>Swapped</th><th>Difference</th></tr></thead>
        <tbody>{''.join(rows)}</tbody></table>
      </div>
      <p>Both versions balance to zero. Checking each account exposes the swap.
      Inspect <a href="examples/finance_ledger/scale/main.prpl">the payment generator</a>
      and <a href="examples/finance_ledger/scale/truth.c">the independent closing calculation</a>.</p>
    </details>"""


def section(root):
    jobs, trials = verified(root)
    chart = "".join(strip(limit,[r for r in trials if int(r["budget_mib"])==limit]) for limit in LIMITS)
    large = jobs["mixed2000000000-64"]
    return f"""\
    <section class="bench-panel" id="ledger-scale">
      <span class="lab-hero-eyebrow">Generated payments · alpha.8 local run</span>
      <h2>One million events per run</h2>
      <p>Each worker posted 900,000 payments and handled 100,000 retries, refusals and adjustments.
      The timer stopped after the balances were committed. Each dot is a run. Lower times are faster.</p>
      <div class="ledger-legend"><span>Default build</span><span>Optimized build</span></div>
      <div class="ledger-run ledger-head"><span>Limit</span><div class="ledger-axis"><span>100</span><span>140</span><span>180 ms</span></div>
        <span>Median ms</span><span>Fastest</span></div>
      {chart}
      <p>The default build had the lower median at every limit. Each trial used one CPU core and a fresh SQLite journal.
      Timing includes process startup, generated input, reconciliation against prepared answers and one synchronous commit.
      No run needed spill space. RSS includes the process launcher.</p>
      <h3>What happened at two billion events?</h3>
      <p>PRPL accepted 1.8 billion payments. It handled 40 million retries, 40 million refusals,
      40 million reversals and 80 million corrections. Peak worker RSS was {large["peak_kib"]:,} KiB.
      A separate run accepted one billion distinct payment IDs. All counts come from generated data.</p>
      {trace(jobs["mixed1000000-64"])}
      <p><a href="benchmarks/ledger_scale/pairs.csv">60 raw trials</a> ·
      <a href="benchmarks/ledger_scale/batches.csv">512 batches</a> ·
      <a href="benchmarks/ledger_scale/runs.json">Account totals and digests</a> ·
      <a href="benchmarks/ledger_scale.zip">Download the project</a> ·
      <a href="examples/README.html#generated-payments">Run the example</a></p>
    </section>"""
