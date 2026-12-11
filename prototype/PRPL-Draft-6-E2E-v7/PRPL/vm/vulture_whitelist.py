"""Names that vulture cannot see being used. Each entry says why it is kept."""

# The interpreter calls e_<Kind> methods by name: getattr(self, "e_" + node.kind).
# The language server calls on_<method> handlers by name, from the LSP method.
# The stdlib registers functions with @reg("name"); the decorator keeps them.
# Exit code 1 is used by `exit`; the name documents it.
EXIT_EXIT  # noqa
# Ctx.in_test is set for test blocks. It is kept for the rule that any() is test-only (backlog B-TOOL-6).
in_test  # noqa
