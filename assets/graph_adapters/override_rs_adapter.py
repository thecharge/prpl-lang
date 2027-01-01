import json
import sys

rel = sys.argv[1]
edge = {
    "edge": "idx:fn",
    "nodes": [f"file:{rel}", f"fn:{rel}::adapter_only"],
    "samples": 1,
    "total_ns": 5,
}
print(json.dumps(edge))
