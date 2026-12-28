"""Independent expected cleanup order, status and source line for each target."""

from prpl_assets import asset_text

CASES = {
    "jumps": (asset_text("hooks/cleanup_cases/jumps.prpl"), "tick0\nd0\nd1\nd2\nclosing res4\n4\n", 14),
    "mutation": (asset_text("hooks/cleanup_cases/mutation.prpl"), "second\nfirst item2 42\n", 8),
    "nested": (asset_text("hooks/cleanup_cases/nested.prpl"), "inner 0\ninner 1\nouter\n", 7),
    "script": (asset_text("hooks/cleanup_cases/script.prpl"), "running\nlast\nend 2\n", None),
    "early": (asset_text("hooks/cleanup_cases/early.prpl"), "running\nend\n", None),
    "fault": (asset_text("hooks/cleanup_cases/fault.prpl"), "two\none\n", 4),
    "main": (asset_text("hooks/cleanup_cases/main.prpl"), "running\nend\nmain\n", None),
}


def expected_error(line):
    return f"F003: index 2 out of bounds for length 1 (line {line})\n" if line else ""
