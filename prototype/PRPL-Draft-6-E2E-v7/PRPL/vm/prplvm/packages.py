"""Packages, names, versions, lock files, workspaces, and capabilities (S-PKG-1 to S-PKG-29)."""

from .fsutil import read_bytes, read_text
import glob
import hashlib
import os
import tomllib

from .errors import CompileError
from .parser import parse

STD_CAPS = {"std/http": ("net", True), "std/os": ("exec", True), "std/gpu": ("gpu", True)}
STD_PACKAGES = {
    "std/http",
    "std/db",
    "std/board",
    "std/bits",
    "std/gpu",
    "std/os",
    "std/fs",
    "std/html",
    "std/once",
    "std/csv",
    "std/stats",
    "std/testing",
    "std/mem",
    "std/queue",
}


class Package:
    def __init__(self, name, root, config, level, is_entry=False, identity=None):
        from .interp import Scope

        self.name, self.root, self.config, self.level, self.is_entry = name, root, config or {}, level, is_entry
        self.identity = identity or name
        self.files = []  # (path, Program)
        self.entry_file = None
        self.types, self.enums, self.exports = {}, {}, set()
        self.imports = {}
        self.globals = Scope(pkg=self)
        self.deps = []
        self.project = None  # (name, root, config) of the package this folder belongs to

    def reset(self):
        """Fresh run-time state, so a package can load into a new VM."""
        from .interp import Scope

        self.globals = Scope(pkg=self)
        self.types, self.enums = {}, {}

    def all_items(self):
        for _, prog in self.files:
            yield from prog.items

    def entry_items(self):
        for path, prog in self.files:
            if path == self.entry_file:
                yield from prog.items

    def compliance(self):
        return self.config.get("compliance", {})

    def capabilities(self):
        return self.config.get("capabilities", None)


class PkgModule:
    """A user package seen from an importer: only exported names are visible (S-PKG-3)."""

    def __init__(self, pkg):
        self.pkg, self.name = pkg, pkg.name

    @property
    def members(self):
        return {n: self.pkg.globals.vars[n] for n in self.pkg.exports if n in self.pkg.globals.vars}


def read_toml(path):
    with open(path, "rb") as f:
        return tomllib.load(f)


def tree_hash(folder):
    """S-PKG-16: SHA-256 of a package's source files."""
    h = hashlib.sha256()
    for p in sorted(glob.glob(os.path.join(folder, "**", "*"), recursive=True)):
        if p.endswith((".prpl", "pkg.toml")) and os.path.isfile(p):
            h.update(os.path.relpath(p, folder).encode())
            h.update(read_bytes(p))
    return h.hexdigest()


def major(version):
    return int(str(version).split(".")[0])


def vtuple(version):
    return tuple(int(x) for x in str(version).split("."))


class Loader:
    def __init__(self, test_mode=False, level=None, registry=None):
        self.test_mode, self.level_override = test_mode, level
        self.cache, self.stack, self.order = {}, [], []
        self.registry = registry or os.environ.get("PRPL_REGISTRY")
        self.workspace = None
        self.lock = None
        self.mvs = {}

    # ---- entry
    def load_entry(self, entry_path):
        entry_path = os.path.abspath(entry_path)
        folder = os.path.dirname(entry_path)
        toml_path = os.path.join(folder, "pkg.toml") if os.path.exists(os.path.join(folder, "pkg.toml")) else None
        if toml_path is None and os.path.isdir(entry_path):
            folder, toml_path = entry_path, os.path.join(entry_path, "pkg.toml")
        if toml_path and os.path.exists(toml_path):
            config = read_toml(toml_path)
            self.find_workspace(folder)
            self.find_lock(folder)
            self.mvs = self.select_versions(folder, config)
            pkg = self.load_folder(folder, config, is_entry=True)
            if os.path.isfile(entry_path):
                pkg.entry_file = entry_path
            else:
                entry = config.get("package", {}).get("entry")
                pkg.entry_file = os.path.join(folder, entry) if entry else None
        else:
            level = self.level_override or 1
            pkg = Package("main", folder, {}, level, True)
            pkg.entry_file = entry_path
            self.cache[entry_path] = pkg
            self.parse_file(pkg, entry_path)
            self.link(pkg)
            self.order.append(pkg)
        return pkg

    def find_workspace(self, folder):
        d = os.path.dirname(os.path.abspath(folder))
        while True:
            p = os.path.join(d, "pkg.toml")
            if os.path.exists(p):
                cfg = read_toml(p)
                if "workspace" in cfg:
                    self.workspace = (d, cfg)
                    return
            parent = os.path.dirname(d)
            if parent == d:
                return
            d = parent

    def find_lock(self, folder):
        root = self.workspace[0] if self.workspace else folder
        p = os.path.join(root, "prpl.lock")
        if os.path.exists(p):
            self.lock = read_toml(p)

    # ---- folders
    def load_folder(self, folder, config, is_entry=False, identity=None, project=None):
        folder = os.path.abspath(folder)
        if folder in self.stack:
            cycle = self.stack[self.stack.index(folder) :] + [folder]
            names = " uses ".join(self.short(p) for p in cycle)
            raise CompileError("E013", 1, "circular import", f"{names}.", "Move the shared parts into a third package.")
        if folder in self.cache:
            return self.cache[folder]
        pkg_cfg = config.get("package", {})
        name = pkg_cfg.get("name", os.path.basename(folder))
        level = self.level_override if (is_entry and self.level_override) else pkg_cfg.get("level", 1)
        if self.workspace and "compliance" not in config:
            config = dict(config)
            config["compliance"] = self.workspace[1].get("workspace", {}).get("compliance", {})
        pkg = Package(name, folder, config, level, is_entry, identity)
        pkg.project = project or (name, folder, config)
        self.cache[folder] = pkg
        self.stack.append(folder)
        for p in sorted(glob.glob(os.path.join(folder, "*.prpl"))):
            if p.endswith("_test.prpl") and not (self.test_mode and is_entry):
                continue
            self.parse_file(pkg, p)
        self.check_dep_keys(pkg)
        self.link(pkg)
        self.stack.pop()
        self.order.append(pkg)
        return pkg

    def short(self, folder):
        return os.path.basename(folder.rstrip("/"))

    def parse_file(self, pkg, path):
        src = read_text(path)
        prog = parse(src, path)
        pkg.files.append((path, prog))
        for item in prog.items:
            if getattr(item, "export", False) and hasattr(item, "name"):
                pkg.exports.add(item.name)
            elif item.kind == "Let" and getattr(item, "export", False) and item.pat.kind == "PName":
                pkg.exports.add(item.pat.name)

    def check_dep_keys(self, pkg):
        """S-PKG-8: a dependency key must not equal a folder of this package."""
        for key in pkg.config.get("dependencies", {}):
            if os.path.isdir(os.path.join(pkg.root, key)):
                raise CompileError(
                    "E014",
                    1,
                    f"two packages are named {key}",
                    f"The folder {key} and the dependency {key} have the same name.",
                    f'Rename the dependency key in pkg.toml, for example {key}_lib = {{ package = "{key}", ... }}.',
                    file=os.path.join(pkg.root, "pkg.toml"),
                )

    # ---- imports
    def link(self, pkg):
        for path, prog in pkg.files:
            seen = {}
            for item in prog.items:
                if item.kind != "Use":
                    continue
                if item.alias is not None:
                    raise CompileError(
                        "E001",
                        item.line,
                        "use has no as",
                        "Package names come from pkg.toml only.",
                        "Remove as, and rename the dependency key in pkg.toml.",
                        file=path,
                    )
                local = item.path.split("/")[-1]
                if local in seen:
                    raise CompileError(
                        "E014",
                        item.line,
                        f"two packages are named {local}",
                        f"{seen[local]} and {item.path} both give the name {local}.",
                        "Rename one dependency key in pkg.toml.",
                        file=path,
                    )
                seen[local] = item.path
                pkg.imports[local] = self.resolve(pkg, item, path)

    def resolve(self, pkg, item, file):

        parts = item.path.split("/")
        if parts[0] == "std":
            if item.path not in STD_PACKAGES:
                raise CompileError(
                    "E002",
                    item.line,
                    f"{item.path} is not a standard package",
                    "The standard library has no package with this name.",
                    "Check the name.",
                    file=file,
                )
            self.check_capability(pkg, item, file)
            return ("std", item.path)
        proj_name, proj_root, proj_cfg = pkg.project or (pkg.name, pkg.root, pkg.config)
        if parts[0] == proj_name:
            folder = os.path.join(proj_root, *parts[1:])
            sub = self.load_folder(
                folder,
                {
                    "package": {"name": parts[-1], "level": pkg.level},
                    "capabilities": proj_cfg.get("capabilities"),
                    "compliance": proj_cfg.get("compliance", {}),
                },
                project=pkg.project,
            )
            pkg.deps.append(sub)
            return PkgModule(sub)
        deps = proj_cfg.get("dependencies", {})
        if parts[0] in deps:
            owner = self.cache.get(proj_root, pkg)
            folder, cfg, identity = self.dep_folder(owner, parts[0], deps[parts[0]], item, file)
            dep = self.load_folder(folder, cfg, identity=identity)
            if len(parts) > 1:
                dep = self.load_folder(os.path.join(folder, *parts[1:]), {"package": {"name": parts[-1], "level": dep.level}})
            pkg.deps.append(dep)
            return PkgModule(dep)
        raise CompileError(
            "E002",
            item.line,
            f"unknown package {item.path}",
            "The first part must be std, this package, or a dependency key.",
            f"Add {parts[0]} to [dependencies] in pkg.toml.",
            file=file,
        )

    def check_capability(self, pkg, item, file):
        caps = pkg.capabilities()
        if caps is None and not pkg.config:
            return  # S-PKG-29: a script without pkg.toml has every capability
        need = STD_CAPS.get(item.path)
        if need is None:
            return
        cap, val = need
        if not (caps or {}).get(cap):
            raise CompileError(
                "E015",
                item.line,
                f"the {cap} capability is missing",
                f"{item.path} needs {cap} = true in pkg.toml.",
                f"Add {cap} = true under [capabilities] in pkg.toml.",
                file=file,
            )

    def dep_folder(self, pkg, key, spec, item, file):
        if isinstance(spec, str):
            spec = {"version": spec}
        if spec.get("workspace"):
            if not self.workspace:
                raise CompileError(
                    "E002",
                    item.line,
                    f"{key} uses the workspace, but there is no workspace",
                    "No pkg.toml with [workspace] was found above this package.",
                    "Add a workspace root, or give a version.",
                    file=file,
                )
            root, wcfg = self.workspace
            for pattern in wcfg["workspace"].get("members", []):
                for m in glob.glob(os.path.join(root, pattern)):
                    mt = os.path.join(m, "pkg.toml")
                    if os.path.exists(mt):
                        cfg = read_toml(mt)
                        if cfg.get("package", {}).get("name") == key:
                            return m, cfg, key
            wdeps = wcfg["workspace"].get("dependencies", {})
            if key in wdeps:
                return self.dep_folder(pkg, key, wdeps[key], item, file)
            raise CompileError(
                "E002",
                item.line,
                f"the workspace has no package {key}",
                "No member and no workspace dependency has this name.",
                f"Add {key} to the workspace.",
                file=file,
            )
        name = spec.get("package", key)
        if "path" in spec:
            folder = os.path.normpath(os.path.join(pkg.root, spec["path"]))
            cfg = (
                read_toml(os.path.join(folder, "pkg.toml"))
                if os.path.exists(os.path.join(folder, "pkg.toml"))
                else {"package": {"name": name}}
            )
            self.verify_lock(name, folder, item, file)
            return folder, cfg, name
        if "git" in spec:
            root = self.workspace[0] if self.workspace else pkg.root
            folder = os.path.join(root, "vendor", name)
            if not os.path.isdir(folder):
                raise CompileError(
                    "E033",
                    item.line,
                    f"{name} is not available",
                    "The VM builds offline. Git packages must be in vendor/.",
                    "Run prpl vendor, or copy the package into vendor/.",
                    file=file,
                )
            self.verify_lock(name, folder, item, file)
            return folder, read_toml(os.path.join(folder, "pkg.toml")), name
        if "version" in spec:
            ident = f"{name}@{major(spec['version'])}"
            version = self.mvs.get(ident, spec["version"])
            folder = self.registry_folder(name, version, item, file)
            self.verify_lock(ident, folder, item, file)
            return folder, read_toml(os.path.join(folder, "pkg.toml")), ident
        raise CompileError(
            "E002",
            item.line,
            f"the dependency {key} has no source",
            "A dependency needs a version, a git URL, or a path.",
            "Add one of them in pkg.toml.",
            file=file,
        )

    def registry_folder(self, name, version, item, file):
        reg = self.registry
        folder = os.path.join(reg or "", name, str(version))
        if not reg or not os.path.isdir(folder):
            raise CompileError(
                "E002",
                item.line,
                f"{name} {version} is not in the registry",
                "The registry folder has no such version.",
                "Set PRPL_REGISTRY, or check the version.",
                file=file,
            )
        return folder

    # ---- minimal version selection (S-PKG-15)
    def select_versions(self, folder, config):
        """Walk the dependency graph. For each identity, pick the highest minimum version that anyone asks for."""
        need = {}
        todo = [(config, folder)]
        seen = set()
        while todo:
            cfg, here = todo.pop()
            for key, spec in cfg.get("dependencies", {}).items():
                if isinstance(spec, str):
                    spec = {"version": spec}
                if "path" in spec:
                    p = os.path.normpath(os.path.join(here, spec["path"]))
                    if p not in seen and os.path.exists(os.path.join(p, "pkg.toml")):
                        seen.add(p)
                        todo.append((read_toml(os.path.join(p, "pkg.toml")), p))
                    continue
                if "version" not in spec or not self.registry:
                    continue
                name = spec.get("package", key)
                ident = f"{name}@{major(spec['version'])}"
                v = vtuple(full_version(spec["version"]))
                if ident not in need or v > need[ident]:
                    need[ident] = v
                folder_v = os.path.join(self.registry, name, ".".join(map(str, v)))
                if folder_v not in seen and os.path.exists(os.path.join(folder_v, "pkg.toml")):
                    seen.add(folder_v)
                    todo.append((read_toml(os.path.join(folder_v, "pkg.toml")), folder_v))
        return {ident: ".".join(map(str, v)) for ident, v in need.items()}

    # ---- lock file (S-PKG-16, S-PKG-17)
    def verify_lock(self, ident, folder, item, file):
        if not self.lock:
            return
        for entry in self.lock.get("package", []):
            if entry.get("identity") == ident:
                actual = tree_hash(folder)
                if entry.get("sha256") != actual:
                    raise CompileError(
                        "E033",
                        item.line,
                        f"{ident} does not match the lock file",
                        "Its files changed after the lock file was written.",
                        "Check the change, then run prpl lock again.",
                        file=file,
                    )


def full_version(v):
    parts = str(v).split(".")
    while len(parts) < 3:
        parts.append("0")
    return ".".join(parts)


def write_lock(loader, root):
    """`prpl lock`: record identity, version, source, and hash of every dependency."""
    lines = ["# prpl.lock: written by prpl lock. Do not edit.", ""]
    for pkg in loader.order:
        if (
            pkg.is_entry
            or pkg.root.startswith(root + os.sep + "")
            and pkg.identity == pkg.name
            and not pkg.config.get("package", {}).get("version")
        ):
            continue
        version = pkg.config.get("package", {}).get("version", "0.0.0")
        lines += [
            "[[package]]",
            f'identity = "{pkg.identity}"',
            f'version = "{version}"',
            f'source = "{os.path.relpath(pkg.root, root)}"',
            f'sha256 = "{tree_hash(pkg.root)}"',
            "",
        ]
    with open(os.path.join(root, "prpl.lock"), "w") as f:
        f.write("\n".join(lines))
