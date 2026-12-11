"""Diagnostics (S-DIA-1, S-DIA-2), faults (S-ERR-7), and control-flow signals."""


class CompileError(Exception):
    """A diagnostic with code, line, message, why, and fix (S-TOOL-2)."""

    def __init__(self, code, line, message, why="", fix="", patch=None, file=None):
        super().__init__(message)
        self.code, self.line, self.message, self.why, self.fix = code, line, message, why, fix
        self.patch, self.file = patch, file

    def to_dict(self):
        d = {"code": self.code, "file": self.file, "line": self.line, "message": self.message, "why": self.why, "fix": {"text": self.fix}}
        if self.patch:
            d["fix"]["patch"] = self.patch
        return d

    def render(self):
        lines = [f"{self.code}: {self.message} (line {self.line})"]
        if self.why:
            lines.append(self.why)
        if self.fix:
            lines.append(f"Fix: {self.fix}")
        return "\n".join(lines)


class Fault(Exception):
    """S-ERR-7. A bug that stops the current task."""

    def __init__(self, code, line, message):
        super().__init__(message)
        self.code, self.line, self.message = code, line, message

    def render(self):
        return f"{self.code}: {self.message} (line {self.line})"


class ReturnSignal(Exception):
    def __init__(self, value):
        self.value = value


class SkipSignal(Exception):
    pass


class StopSignal(Exception):
    pass


class ExitSignal(Exception):
    def __init__(self, message, code):
        self.message, self.code = message, code
