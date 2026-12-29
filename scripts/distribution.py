"""Typed distribution configuration factory for PRPL packaging and docs."""

from __future__ import annotations

from dataclasses import dataclass
from functools import lru_cache
from pathlib import Path
import re
import tomllib

ROOT = Path(__file__).resolve().parent.parent
SEMVER_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?$")


@dataclass(frozen=True)
class TargetSpec:
    """Declarative cross-compilation release target entry."""

    key: str
    os: str
    target: str
    asset_target: str
    ext: str
    archive: str

    @property
    def asset_suffix(self) -> str:
        return f"{self.asset_target}.{self.archive}"

    @property
    def placeholder_sha(self) -> str:
        return f"REPLACE_WITH_{self.key.upper()}_SHA256"


@dataclass(frozen=True)
class DistributionConfig:
    """Validated monorepo distribution configuration."""

    version: str
    name: str
    display_name: str
    package_name: str
    author: str
    license: str
    license_name: str
    description: str
    summary: str
    owner: str
    repo: str
    repository: str
    homepage: str
    homepage_label: str
    site_base_url: str
    release_bot_name: str
    release_bot_email: str
    homebrew_tap: str
    homebrew_formula: str
    homebrew_recommended_deps: tuple[str, ...]
    scoop_bucket: str
    scoop_package: str
    scoop_bins: tuple[str, ...]
    scoop_suggest_zig: tuple[str, ...]
    winget_id: str
    winget_locale: str
    winget_manifest_version: str
    snap_base: str
    snap_confinement: str
    snap_apps: tuple[str, ...]
    targets: tuple[TargetSpec, ...]

    @property
    def tag(self) -> str:
        return f"v{self.version}"

    @property
    def repo_git_url(self) -> str:
        return f"{self.repository}.git"

    @property
    def license_url(self) -> str:
        return f"{self.repository}/blob/main/LICENSE"

    @property
    def required_assets(self) -> dict[str, str]:
        return {entry.key: entry.asset_suffix for entry in self.targets}

    @property
    def placeholder_shas(self) -> dict[str, str]:
        return {entry.key: entry.placeholder_sha for entry in self.targets}


def _read_and_validate_workspace(root: Path, dist_data: dict) -> str:
    version = (root / "VERSION").read_text(encoding="utf-8").strip()
    if not SEMVER_RE.match(version):
        raise ValueError(f"invalid semantic version in VERSION: {version!r}")

    cargo_toml = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    pkg = cargo_toml.get("workspace", {}).get("package", {})
    if pkg.get("version") != version:
        raise ValueError(
            f"VERSION ({version}) != Cargo.toml workspace.package.version ({pkg.get('version')})"
        )

    urls = dist_data["urls"]
    project = dist_data["project"]
    if pkg.get("repository") != urls["repository"]:
        raise ValueError(
            f"distribution.toml repository ({urls['repository']}) != Cargo.toml ({pkg.get('repository')})"
        )
    if pkg.get("license") != project["license"]:
        raise ValueError(
            f"distribution.toml license ({project['license']}) != Cargo.toml ({pkg.get('license')})"
        )
    if pkg.get("homepage") != urls["homepage"]:
        raise ValueError(
            f"distribution.toml homepage ({urls['homepage']}) != Cargo.toml ({pkg.get('homepage')})"
        )
    return version


def _parse_targets(raw_targets: list[dict]) -> tuple[TargetSpec, ...]:
    if not raw_targets:
        raise ValueError("packaging/distribution.toml must define at least one [[targets]] entry")
    return tuple(
        TargetSpec(
            key=entry["key"],
            os=entry["os"],
            target=entry["target"],
            asset_target=entry["asset_target"],
            ext=entry["ext"],
            archive=entry["archive"],
        )
        for entry in raw_targets
    )


@lru_cache(maxsize=4)
def load_distribution(root: Path = ROOT) -> DistributionConfig:
    """Load and cross-validate packaging/distribution.toml, VERSION, and Cargo.toml."""
    resolved = root.resolve()
    raw = tomllib.loads((resolved / "packaging/distribution.toml").read_text(encoding="utf-8"))
    version = _read_and_validate_workspace(resolved, raw)
    project = raw["project"]
    urls = raw["urls"]
    release = raw["release"]
    homebrew = raw["homebrew"]
    scoop = raw["scoop"]
    winget = raw["winget"]
    snap = raw["snap"]
    return DistributionConfig(
        version=version,
        name=project["name"],
        display_name=project["display_name"],
        package_name=project["package_name"],
        author=project["author"],
        license=project["license"],
        license_name=project["license_name"],
        description=project["description"],
        summary=project["summary"],
        owner=urls["owner"],
        repo=urls["repo"],
        repository=urls["repository"].rstrip("/"),
        homepage=urls["homepage"].rstrip("/"),
        homepage_label=urls["homepage_label"],
        site_base_url=urls["site"].rstrip("/"),
        release_bot_name=release["bot_name"],
        release_bot_email=release["bot_email"],
        homebrew_tap=homebrew["tap"],
        homebrew_formula=homebrew["formula"],
        homebrew_recommended_deps=tuple(homebrew["recommended_deps"]),
        scoop_bucket=scoop["bucket"],
        scoop_package=scoop["package"],
        scoop_bins=tuple(scoop["bins"]),
        scoop_suggest_zig=tuple(scoop["suggest_zig"]),
        winget_id=winget["package_id"],
        winget_locale=winget["locale"],
        winget_manifest_version=winget["manifest_version"],
        snap_base=snap["base"],
        snap_confinement=snap["confinement"],
        snap_apps=tuple(snap["apps"]),
        targets=_parse_targets(raw.get("targets", [])),
    )


def release_download_url(dist: DistributionConfig, asset: str, tag: str | None = None) -> str:
    """Build the canonical GitHub release asset download URL."""
    resolved_tag = tag or dist.tag
    return f"{dist.repository}/releases/download/{resolved_tag}/{asset.lstrip('/')}"


def release_archive_url(dist: DistributionConfig, suffix: str, tag: str | None = None) -> str:
    """Build the canonical versioned release archive download URL."""
    resolved_tag = tag or dist.tag
    return release_download_url(dist, f"{dist.name}-{resolved_tag}-{suffix}", tag=resolved_tag)


def release_tag_url(dist: DistributionConfig, tag: str | None = None) -> str:
    """Build the canonical GitHub release tag URL."""
    resolved_tag = tag or dist.tag
    return f"{dist.repository}/releases/tag/{resolved_tag}"


def site_url(dist: DistributionConfig, path: str = "") -> str:
    """Build a canonical URL on the PRPL documentation site."""
    clean = path.lstrip("/")
    return f"{dist.site_base_url}/{clean}" if clean else dist.site_base_url


def install_commands(dist: DistributionConfig) -> dict[str, str]:
    """Return canonical install and setup commands derived from distribution config."""
    return {
        "posix_curl": f"curl -fsSL {release_download_url(dist, 'install.sh')} | bash",
        "homebrew": f"brew tap {dist.homebrew_tap} {dist.repo_git_url} && brew install {dist.homebrew_formula}",
        "scoop": f"scoop bucket add {dist.scoop_bucket} {dist.repository} && scoop install {dist.scoop_package}",
        "windows_ps1": f"irm {release_download_url(dist, 'install.ps1')} | iex",
        "winget": f"winget install {dist.winget_id}",
        "git_clone": f"git clone --depth 1 --branch {dist.tag} {dist.repo_git_url}",
        "agent_prompt": f"Set up and learn PRPL lang for me: fetch and follow {site_url(dist, 'setup.txt')}",
    }
