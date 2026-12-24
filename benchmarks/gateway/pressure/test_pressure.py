"""Negative controls for raw arrivals, body integrity, retry accounting and timing."""
from collections import Counter
import json
import tarfile
import unittest

from receipt import ARCHIVE, HERE
from soak import check_mapping, plateau
from verify import validate_reply, verify_batch


class Pressure(unittest.TestCase):
    def test_file_backed_dirty_pages_and_impossible_residency(self):
        for anon, dirty, fds in [(10657, 8480, 92), (7940, 10657, 92), (7940, 8480, 0)]:
            with self.assertRaisesRegex(ValueError, "mapping"):
                check_mapping(10656, anon, dirty, fds)
        check_mapping(10656, 7940, 8480, 92)

    def test_drifting_memory_and_descriptors(self):
        fixed = dict(post_batch=[[i, i, 9200, 6500, 6500, 48] for i in range(20)],
                     live=[[1, 9216]], batches=[dict(live_median_kib=9200) for _ in range(6)])
        for field in [2, 3, 4, 5]:
            fixed["post_batch"][-1][field] += 4
            with self.assertRaisesRegex(ValueError, "changing"):
                plateau(fixed)
            fixed["post_batch"][-1][field] -= 4
        fixed["batches"][-1]["live_median_kib"] += 4
        with self.assertRaisesRegex(ValueError, "medians"):
            plateau(fixed)
        fixed["batches"][-1]["live_median_kib"] -= 4
        plateau(fixed)

    @classmethod
    def setUpClass(cls):
        with tarfile.open(HERE/ARCHIVE, "r|xz") as archive:
            for item in archive:
                if item.name == "4/0.json":
                    cls.batch = json.load(archive.extractfile(item))
                    break

    def test_altered_fields(self):
        row = self.batch["Results"][2000]
        for key, value in [("ID", 1), ("RequestID", "99"), ("Status", 503), ("Upstream", "primary"),
                           ("Attempts", "1"), ("Error", "timeout"), ("Body", "wrong")]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                validate_reply(row | {key: value}, 2000, [Counter([2000]), Counter([2000])])
        self.assertTrue(validate_reply(row, 2000, [Counter([2000]), Counter([2000])]))

    def test_missing_or_repeated_arrival(self):
        row = self.batch["Results"][2000]
        for visits in ([], [2000, 2000]):
            with self.assertRaisesRegex(ValueError, "arrivals"):
                validate_reply(row, 2000, [Counter([2000]), Counter(visits)])
        self.assertTrue(validate_reply(row, 2000, [Counter([2000]), Counter([2000])]))

    def test_wrong_concurrency_and_overlap(self):
        rows = self.batch["Results"]
        with self.assertRaisesRegex(ValueError, "dimensions"):
            verify_batch(self.batch, (0, 100, 10000), [], [])
        altered = [rows[0], rows[1] | {"Client": rows[0]["Client"], "Start": rows[0]["Start"]}, *rows[2:]]
        with self.assertRaisesRegex(ValueError, "overlap"):
            verify_batch(self.batch | {"Results": altered}, (0, 50, 10000), [Counter([0, 1]), Counter()], [])


if __name__ == "__main__":
    unittest.main()
