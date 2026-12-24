"""Check the exact group transcript printed in the GPU and embedded guide."""
from pathlib import Path
import sys

GUIDE = Path(__file__).resolve().parents[1]/"docs/guides/gpu-and-embedded.md"


def verify(transcript, guide):
    expected = "```text\n" + transcript + "```\n"
    if not transcript.startswith("Discarded(Missing(Ordinal(Cpu, 2)))\n") or guide.count(expected) != 1:
        raise ValueError("Host group transcript differs from the walkthrough")


if __name__ == "__main__":
    verify(Path(sys.argv[1]).read_text(), GUIDE.read_text())
