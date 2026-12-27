"""Authenticated, resumable Cargo detector evidence in the SQLite hypergraph."""

from contextlib import closing
import hmac
import json

import hypergraph_db as graph
import mutation_bundle_controls as baseline
import release_receipts as receipts


PURPOSE = "cargo-replacement-v1"
STATUS = "status:sealed_cargo_replacement"


def package_records(entries, package):
    return [entry for entry in entries if entry["target"].split("/")[0] == package]


def identity(conn, package, cache_key, pristine, controls, manifest):
    original = package_records(pristine, package)
    instrumented = package_records(manifest, package)
    if [(r["target"], r["tests"]) for r in original] != [
            (r["target"], r["tests"]) for r in instrumented]:
        raise ValueError("Pristine and instrumented Cargo tests differ")
    closure = graph.crate_closure_digest(conn, package, graph.ROOT)
    scope = receipts.fingerprint(dict(policy=cache_key, pristine=original, instrumented=instrumented,
                                      controls=package_records(controls, package)))
    return f"closure:{closure}", f"scope:{scope}"


def file_versions(targets):
    """Guard the interval between a manifest hash and every incremental checkpoint."""
    versions = []
    for target in targets:
        stat = target.path.lstat()
        versions.append((stat.st_dev, stat.st_ino, stat.st_size, stat.st_ctime_ns, stat.st_mtime_ns))
    return versions


class Evidence:
    def __init__(self, cache_key, cases, ids, pristine, controls, manifest, validate):
        if not isinstance(cache_key, str) or not cache_key:
            raise ValueError("Expected Cargo mutation policy identity")
        baseline.verify(controls, pristine)
        packages = {row["package"] for row in cases.values()}
        if {entry["target"].split("/")[0] for entry in pristine} != packages:
            raise ValueError("Wrong baseline packages")
        self.validate = validate
        self.key = receipts.private_key(True)
        with closing(graph.connect(graph.DEFAULT_DB)) as conn:
            scopes = {pkg: identity(conn, pkg, cache_key, pristine, controls, manifest)
                      for pkg in packages}
        self.labels = {}
        for number in ids:
            row = cases[number]
            package = row["package"]
            self.labels[number] = ["run:cargo_replay", "crate:" + package, STATUS,
                                   "row:" + receipts.fingerprint(row), *scopes[package],
                                   f"replacement:{number}"]

    def decode(self, edge):
        *labels, body, mac, samples, nanos = edge
        try:
            result = json.loads(body)
            number = result["id"]
            if type(number) is not int or labels != self.labels.get(number):
                return None
            expected = receipts.authenticate(self.key, PURPOSE, [labels, result])
            if not hmac.compare_digest(mac, expected):
                return None
            if samples != 1 or nanos != round(result["seconds"] * 1_000_000_000):
                return None
            self.validate(result)
            return result
        except (KeyError, TypeError, ValueError, OverflowError, RecursionError):
            return None

    def load(self):
        found = {}
        with closing(graph.connect(graph.DEFAULT_DB)) as conn:
            # Corrupt text in one record should invalidate that record alone.
            conn.text_factory = lambda raw: raw.decode("utf-8", errors="replace")
            # Keep the encoded body outside the seven scheduling columns.
            for edge in graph.query_by_node(conn, STATUS, range(9)):
                if result := self.decode(edge):
                    found[result["id"]] = result
        return found

    def store(self, records):
        """One transaction per finished batch, including the final partial batch."""
        with closing(graph.connect(graph.DEFAULT_DB)) as conn, conn:
            conn.execute("BEGIN IMMEDIATE")
            for result in records:
                self.validate(result)
                labels = self.labels[result["id"]]
                mac = receipts.authenticate(self.key, PURPOSE, [labels, result])
                body = receipts.encode(result).decode()
                graph.add_hyperedge(conn, [*labels, body, mac], samples=1,
                                    total_ns=round(result["seconds"] * 1_000_000_000))
