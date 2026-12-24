"""Recompute the winning configurations from the upstream runner's individual reports."""

from hashlib import sha256
import json
import math


ALPHA8_DIGEST = "88a298160861ab0dec48163f52dab7efb183b6c3f2be150a8d80f2b2c0de063b"


def reviewed_comparison(folder):
    """Pin the sampled peaks too. The upstream search reports omit process memory."""
    manifest = sha256()
    files = sorted(folder.iterdir())
    for path in files:
        manifest.update(f"{sha256(path.read_bytes()).hexdigest()}  {path.name}\n".encode())
    if len(files) != 13 or manifest.hexdigest() != ALPHA8_DIGEST:
        raise ValueError("Missing or substituted alpha.8 DBpedia measurement")
    return {label: engine_rows(folder, label.lower() + "-rest-sq8-m64-ef512",
                               "dbpedia-openai-100K-1536-angular", qualify=True)
            for label in ("PRPL", "Qdrant")}


def measured(value):
    return type(value) in (float, int) and math.isfinite(value) and value > 0


def read_run(path, name, dataset):
    report = json.loads(path.read_bytes())
    params, results = report["params"], report["results"]
    if (params["experiment"], params["dataset"], params["engine"]) != (name, dataset, "qdrant_native"):
        raise ValueError("Wrong experiment, dataset or adapter")
    if not measured(results["total_time"]):
        raise ValueError("Invalid run duration")
    return params, results


def upload_duration(folder, name, dataset):
    files = list(folder.glob(f"{name}-{dataset}-upload-*.json"))
    if len(files) != 1:
        raise ValueError("Expected one upload report per engine")
    params, results = read_run(files[0], name, dataset)
    if (params["parallel"], params["batch_size"]) != (16, 1024):
        raise ValueError("Wrong upload settings")
    if params["hnsw_config"] != {"m": 64, "ef_construct": 512}:
        raise ValueError("Wrong graph settings")
    scalar = {"type": "int8", "quantile": 0.99, "always_ram": True}
    if params["quantization_config"] != {"scalar": scalar}:
        raise ValueError("Wrong quantization settings")
    if not measured(results["upload_time"]) or results["upload_time"] > results["total_time"]:
        raise ValueError("Invalid upload duration")
    return results["upload_time"], results["total_time"]


def search_metrics(params, results):
    width = params["config"]["hnsw_ef"]
    expected = dict(exact=False, hnsw_ef=width, quantization=dict(rescore=True, oversampling=4))
    if params["config"] != expected or params["top"] != 10:
        raise ValueError("Wrong search settings")
    stats = {key: results[key] for key in ("mean_time", "p95_time", "p99_time", "rps")}
    if not all(map(measured, stats.values())) or stats["p95_time"] > stats["p99_time"]:
        raise ValueError("Invalid upstream latency or throughput")
    recall = results["mean_precisions"]
    if type(recall) not in (int, float) or not 0 <= recall <= 1:
        raise ValueError("Invalid upstream recall")
    return dict(stats, recall=recall, ef=width, parallel=params["parallel"])


def engine_rows(folder, name, dataset, *, qualify=False):
    upload, total = upload_duration(folder, name, dataset)
    raw = {}
    for path in folder.glob(f"{name}-{dataset}-search-*.json"):
        metrics = search_metrics(*read_run(path, name, dataset))
        key = metrics["parallel"], metrics["ef"]
        if key in raw:
            raise ValueError("Duplicate search configuration")
        raw[key] = metrics
    rows = json.loads((folder / f"{name}.json").read_bytes())
    if len(rows) != 4 or len(raw) != 4 or not measured(rows[0]["peakKiB"]):
        raise ValueError("Incomplete engine measurements")
    for row, key in zip(rows, ((1, 64), (1, 128), (100, 64), (100, 128)), strict=True):
        expected = dict(name=name, dataset=dataset, upload=upload, peakKiB=rows[0]["peakKiB"])
        if qualify or "uploadAndIndex" in row:
            expected["uploadAndIndex"] = total
        if key not in raw or row != {**expected, **raw[key]}:
            raise ValueError("Engine summary differs from raw results")
    return rows


def qualify_100k(rows):
    # engine_rows verifies order, completeness and finite measurements against all raw reports.
    serial, _, concurrent, _ = rows
    if serial["upload"] >= 10 or serial["uploadAndIndex"] > 39.6 or serial["peakKiB"] > 1.6 * 1024**2:
        raise ValueError("DBpedia 100K ef=64 upload, indexing or peak RSS gate failed")
    if serial["rps"] < 360 or concurrent["rps"] < 1270 or any(row["recall"] < 0.997 for row in rows):
        raise ValueError("DBpedia 100K ef=64 throughput or recall gate failed")


def verify_winners(folder, dataset, winners):
    for engine in ("prpl", "qdrant"):
        name = f"{engine}-rest-sq8-m64-ef512"
        rows = engine_rows(folder, name, dataset, qualify=True)
        if engine == "prpl" and dataset == "dbpedia-openai-100K-1536-angular":
            qualify_100k(rows)
        for winner in winners:
            if winner["name"] != name:
                continue
            eligible = [row for row in rows if row["parallel"] == winner["parallel"]
                        and row["recall"] >= winner["target"]]
            if not eligible or winner != dict(max(eligible, key=lambda row: row["rps"]), target=winner["target"]):
                raise ValueError("Scoreboard does not match the fastest qualifying run")
