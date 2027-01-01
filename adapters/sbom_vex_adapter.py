#!/usr/bin/env python3
"""External PRPL hypergraph adapter for CycloneDX, SPDX, OpenVEX, and CSAF VEX JSON."""

from __future__ import annotations

import json
import pathlib
import sys
from collections.abc import Iterable

FAST_MARKERS = ("CycloneDX", "spdxVersion", "openvex", "csaf_vex")

VALID_VEX_JUSTIFICATIONS = frozenset(
    {
        "component_not_present",
        "vulnerable_code_not_present",
        "vulnerable_code_not_in_execute_path",
        "vulnerable_code_cannot_be_controlled_by_adversary",
        "inline_mitigations_already_exist",
    }
)

CSAF_STATUS_MAP = {
    "known_not_affected": "not_affected",
    "known_affected": "affected",
    "fixed": "fixed",
    "under_investigation": "under_investigation",
}


def has_sbom_or_vex_marker(raw: str) -> bool:
    """Fast-path check to skip non-SBOM/non-VEX JSON files before parsing."""
    if "CycloneDX" in raw or "spdxVersion" in raw:
        return True
    lower = raw.lower()
    return "openvex" in lower or "csaf_vex" in lower


def is_openvex_doc(doc: dict[str, object]) -> bool:
    """Return True if doc declares an OpenVEX @context."""
    ctx = doc.get("@context")
    if isinstance(ctx, str):
        return "openvex" in ctx.lower()
    if isinstance(ctx, list):
        return any(isinstance(item, str) and "openvex" in item.lower() for item in ctx)
    return False


def is_csaf_vex_doc(doc: dict[str, object]) -> bool:
    """Return True if doc is a CSAF VEX document."""
    document = doc.get("document")
    if not isinstance(document, dict):
        return False
    return str(document.get("category", "")).strip().lower() == "csaf_vex"


def make_sbom_pkg(rel_path: str, purl: str, name: str, ver: str) -> dict[str, object]:
    """Build an idx:sbom_pkg hyperedge."""
    return {
        "edge": "idx:sbom_pkg",
        "nodes": [f"file:{rel_path}", f"purl:{purl}", f"pkg_name:{name}", f"pkg_ver:{ver}"],
    }


def make_vex_status(
    rel_path: str, vuln_id: str, status: str, justification: str
) -> dict[str, object]:
    """Build an idx:vex_status hyperedge."""
    return {
        "edge": "idx:vex_status",
        "nodes": [
            f"file:{rel_path}",
            f"vuln:{vuln_id}",
            f"status:{status}",
            f"justification:{justification}",
        ],
    }


def make_vex_violation(rel_path: str, vuln_id: str) -> dict[str, object]:
    """Build an idx:vex_violation hyperedge for missing not_affected justification."""
    return {
        "edge": "idx:vex_violation",
        "nodes": [f"file:{rel_path}", "rule:VEX-MISSING-JUSTIFICATION", f"vuln:{vuln_id}"],
    }


def extract_cyclonedx(rel_path: str, doc: dict[str, object]) -> list[dict[str, object]]:
    """Extract idx:sbom_pkg edges from a CycloneDX JSON document."""
    components = doc.get("components")
    if not isinstance(components, list):
        return []
    edges: list[dict[str, object]] = []
    for comp in components:
        if not isinstance(comp, dict):
            continue
        name = str(comp.get("name", "")).strip() or "unknown"
        ver = str(comp.get("version", "")).strip() or "unknown"
        purl = str(comp.get("purl", "")).strip() or f"pkg:generic/{name}@{ver}"
        edges.append(make_sbom_pkg(rel_path, purl, name, ver))
    return edges


def extract_spdx_purl(pkg: dict[str, object], name: str, ver: str) -> str:
    """Resolve a package PURL from SPDX externalRefs or fall back to generic PURL."""
    refs = pkg.get("externalRefs")
    if isinstance(refs, list):
        for ref in refs:
            if isinstance(ref, dict) and ref.get("referenceType") == "purl":
                locator = str(ref.get("referenceLocator", "")).strip()
                if locator:
                    return locator
    return f"pkg:generic/{name}@{ver}"


def extract_spdx(rel_path: str, doc: dict[str, object]) -> list[dict[str, object]]:
    """Extract idx:sbom_pkg edges from an SPDX JSON document."""
    packages = doc.get("packages")
    if not isinstance(packages, list):
        return []
    edges: list[dict[str, object]] = []
    for pkg in packages:
        if not isinstance(pkg, dict):
            continue
        name = str(pkg.get("name", "")).strip() or "unknown"
        ver = str(pkg.get("versionInfo", "")).strip() or "unknown"
        purl = extract_spdx_purl(pkg, name, ver)
        edges.append(make_sbom_pkg(rel_path, purl, name, ver))
    return edges


def resolve_openvex_vuln(stmt: dict[str, object]) -> str:
    """Extract vulnerability identifier from an OpenVEX statement."""
    vuln = stmt.get("vulnerability")
    if isinstance(vuln, dict):
        for key in ("name", "@id", "id"):
            val = str(vuln.get(key, "")).strip()
            if val:
                return val
    elif isinstance(vuln, str) and vuln.strip():
        return vuln.strip()
    return "unknown"


def extract_openvex(rel_path: str, doc: dict[str, object]) -> list[dict[str, object]]:
    """Extract idx:vex_status and idx:vex_violation edges from OpenVEX JSON."""
    statements = doc.get("statements")
    if not isinstance(statements, list):
        return []
    edges: list[dict[str, object]] = []
    for stmt in statements:
        if not isinstance(stmt, dict):
            continue
        vuln_id = resolve_openvex_vuln(stmt)
        status = str(stmt.get("status", "")).strip().lower() or "unknown"
        raw_just = str(stmt.get("justification", "")).strip().lower()
        justification = raw_just or "none"
        edges.append(make_vex_status(rel_path, vuln_id, status, justification))
        if status == "not_affected" and raw_just not in VALID_VEX_JUSTIFICATIONS:
            edges.append(make_vex_violation(rel_path, vuln_id))
    return edges


def resolve_csaf_justification(vuln: dict[str, object]) -> str:
    """Return the first valid CSAF VEX flag justification label, if present."""
    flags = vuln.get("flags")
    if not isinstance(flags, list):
        return ""
    for flag in flags:
        if isinstance(flag, dict):
            label = str(flag.get("label", "")).strip().lower()
            if label in VALID_VEX_JUSTIFICATIONS:
                return label
    return ""


def extract_csaf_vex(rel_path: str, doc: dict[str, object]) -> list[dict[str, object]]:
    """Extract idx:vex_status and idx:vex_violation edges from CSAF VEX JSON."""
    vulns = doc.get("vulnerabilities")
    if not isinstance(vulns, list):
        return []
    edges: list[dict[str, object]] = []
    for vuln in vulns:
        if not isinstance(vuln, dict):
            continue
        vuln_id = str(vuln.get("cve") or vuln.get("title") or "unknown").strip()
        pstatus = vuln.get("product_status")
        if not isinstance(pstatus, dict):
            continue
        flag_just = resolve_csaf_justification(vuln)
        for csaf_key, norm_status in CSAF_STATUS_MAP.items():
            products = pstatus.get(csaf_key)
            if not isinstance(products, list) or not products:
                continue
            justification = flag_just if norm_status == "not_affected" and flag_just else "none"
            edges.append(make_vex_status(rel_path, vuln_id, norm_status, justification))
            if norm_status == "not_affected" and flag_just not in VALID_VEX_JUSTIFICATIONS:
                edges.append(make_vex_violation(rel_path, vuln_id))
    return edges


def scan_sbom_vex_doc(rel_path: str, doc: dict[str, object]) -> list[dict[str, object]]:
    """Dispatch SBOM and VEX extractors and deduplicate emitted edges."""
    edges: list[dict[str, object]] = []
    if doc.get("bomFormat") == "CycloneDX":
        edges.extend(extract_cyclonedx(rel_path, doc))
    if "spdxVersion" in doc:
        edges.extend(extract_spdx(rel_path, doc))
    if is_openvex_doc(doc):
        edges.extend(extract_openvex(rel_path, doc))
    if is_csaf_vex_doc(doc):
        edges.extend(extract_csaf_vex(rel_path, doc))
    return deduplicate_edges(edges)


def deduplicate_edges(edges: Iterable[dict[str, object]]) -> list[dict[str, object]]:
    """Preserve deterministic order while removing duplicate hyperedges."""
    seen: set[tuple[str, tuple[str, ...]]] = set()
    unique: list[dict[str, object]] = []
    for item in edges:
        key = (str(item["edge"]), tuple(str(n) for n in item["nodes"]))  # type: ignore[index]
        if key not in seen:
            seen.add(key)
            unique.append(item)
    return unique


def resolve_paths(argv: list[str]) -> tuple[str, str]:
    """Read (rel_path, abs_path) from CLI arguments or stdin JSON payload."""
    if len(argv) >= 3:
        return argv[1], argv[2]
    raw = sys.stdin.read().strip()
    if not raw:
        return "", ""
    payload = json.loads(raw)
    return str(payload.get("rel_path", "")), str(payload.get("abs_path", ""))


def main(argv: list[str]) -> int:
    """Entry point for the PRPL external SBOM + VEX adapter."""
    rel_path, abs_path = resolve_paths(argv)
    if not rel_path or not abs_path:
        return 0
    try:
        raw = pathlib.Path(abs_path).read_text(encoding="utf-8", errors="replace")
    except OSError:
        return 0
    if not has_sbom_or_vex_marker(raw):
        return 0
    try:
        doc = json.loads(raw)
    except json.JSONDecodeError:
        return 0
    if not isinstance(doc, dict):
        return 0
    for edge in scan_sbom_vex_doc(rel_path, doc):
        sys.stdout.write(json.dumps(edge, separators=(",", ":")) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
