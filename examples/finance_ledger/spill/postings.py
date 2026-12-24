"""Generate mixed events in reverse submission order, independent of the PRPL decoder."""
from pathlib import Path
import sys


def row(seq, seed):
    block, slot = divmod(seq, 100)
    redirected = {90:2, 91:89, 94:5, 95:21, 96:1, 97:3, 98:44, 99:80}
    key = block * 100 + redirected.get(slot, slot)
    amount = 100 + (key * 7919 + seed) % 99991
    if slot in (94, 95):
        amount = 0
    elif slot >= 96:
        amount += 37
    elif slot == 92:
        amount = -1
    fee = 1 + amount % 97 if amount > 0 else 0
    if slot == 93:
        fee = amount + 1
    return f"{seq}|{key}|{amount}|{fee}\n"


def generate(destination, count, seed):
    if not 0 < count <= 2_000_000_000 or count % 100 or not 0 <= seed <= 2**31 - 1:
        raise ValueError("invalid input range")
    with destination.open("x", encoding="ascii") as output:
        for i in reversed(range(count)):
            output.write(row(i, seed))


if __name__ == "__main__":
    generate(Path(sys.argv[1]), int(sys.argv[2]), int(sys.argv[3]))
