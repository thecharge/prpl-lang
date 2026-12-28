"""Shared loader for standalone PRPL source files stored under assets/prpl/."""

from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ASSETS_ROOT = ROOT / "assets" / "prpl"


def asset_path(rel: str) -> Path:
    return ASSETS_ROOT / rel


def asset_text(rel: str) -> str:
    return asset_path(rel).read_text(encoding="utf-8")
