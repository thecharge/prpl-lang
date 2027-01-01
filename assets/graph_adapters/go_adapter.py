import json
import sys

rel = sys.argv[1]
edges = [
    {
        "edge": "idx:fn",
        "nodes": [f"file:{rel}", f"fn:{rel}::main", "lines:12"],
        "samples": 2,
        "total_ns": 12,
    },
    {
        "edge": "idx:call",
        "nodes": [f"fn:{rel}::main", f"fn:{rel}::helper"],
    },
]
for item in edges:
    print(json.dumps(item))
