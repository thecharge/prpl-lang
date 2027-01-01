"""Negative fixture: bounded session cache with explicit eviction."""


class BoundedSessionStore:
    def __init__(self, max_entries: int = 1024) -> None:
        self.max_entries = max_entries
        self.sessions: list[str] = []

    def record(self, session_id: str) -> None:
        if len(self.sessions) >= self.max_entries:
            self.sessions.pop(0)
        self.sessions.append(session_id)
