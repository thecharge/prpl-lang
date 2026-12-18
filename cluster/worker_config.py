"""Execution limits and associated worker diagnostics."""

import os
from dataclasses import dataclass, field

MAX_STAGE_ITEMS = 100_000
STAGE_LIMIT_ERROR = f"stage batch exceeds {MAX_STAGE_ITEMS:,} items"


@dataclass(frozen=True)
class WorkerSettings:
    node_id: int
    port: int
    compiler: str
    token: str = field(repr=False)

    @classmethod
    def from_env(cls, env=None):
        source = os.environ if env is None else env
        return cls(
            int(source.get("PRPL_NODE_ID", "1")),
            int(source.get("PRPL_PORT", "9101")),
            source.get("PRPL_BIN", "/opt/prpl/prpl"),
            source.get("PRPL_CLUSTER_TOKEN", ""),
        )
