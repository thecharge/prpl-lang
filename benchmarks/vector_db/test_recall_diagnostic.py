"""Exercise the loss partition independently from server measurements."""

import unittest

from recall_compare import validate
from recall_diagnostic import classify


class RecallPartition(unittest.TestCase):
    def setUp(self):
        self.trace = dict(visited=list(range(100)), beam=list(range(64)), shortlist=list(range(40)))
        self.ids = list(range(10))

    def test_each_loss_has_one_owner(self):
        truth = {0, 1, 2, 3, 4, 5, 11, 45, 70, 111}
        self.assertEqual(classify(truth, self.trace, self.ids), dict(
            hits=set(range(6)), rerank={11}, outside_shortlist={45}, outside_beam={70}, unvisited={111}))

    def test_reject_reordered_or_overlapping_evidence(self):
        truth = set(self.ids)
        row = dict(query=1, **classify(truth, self.trace, self.ids))
        self.assertEqual(validate(row, 1, truth), truth)
        with self.assertRaises(ValueError):
            validate(row, 2, truth)
        with self.assertRaises(ValueError):
            validate({**row, "rerank": [0]}, 1, truth)

    def test_reject_incomplete_evidence_then_recover(self):
        truth = set(self.ids)
        for key in self.trace:
            with self.assertRaises(ValueError):
                classify(truth, {**self.trace, key: self.trace[key][1:]}, self.ids)
        with self.assertRaises(ValueError):
            classify(truth, self.trace, [0] * 10)
        self.assertEqual(classify(truth, self.trace, self.ids)["hits"], truth)


if __name__ == "__main__":
    unittest.main()
