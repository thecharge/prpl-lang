"""Positive fixture: unbounded stateful session cache growth with no eviction."""


class SessionStore:
    def __init__(self) -> None:
        self.sessions: list[str] = []

    def record(self, session_id: str) -> None:
        self.sessions.append(session_id)
