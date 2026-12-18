"""Check the cluster worker's configuration boundary."""

import unittest

from worker_config import WorkerSettings


class WorkerSettingsTests(unittest.TestCase):
    def test_defaults(self):
        self.assertEqual(WorkerSettings.from_env({}), WorkerSettings(1, 9101, "/opt/prpl/prpl", ""))

    def test_override_and_token_privacy(self):
        settings = WorkerSettings.from_env({
            "PRPL_NODE_ID": "3",
            "PRPL_PORT": "9012",
            "PRPL_BIN": "/app/prpl",
            "PRPL_CLUSTER_TOKEN": "fixture-only",
        })
        self.assertEqual(settings, WorkerSettings(3, 9012, "/app/prpl", "fixture-only"))
        self.assertNotIn("fixture-only", repr(settings))

    def test_invalid_integer_then_valid_override(self):
        for key in ("PRPL_NODE_ID", "PRPL_PORT"):
            with self.subTest(key=key):
                with self.assertRaises(ValueError):
                    WorkerSettings.from_env({key: "invalid"})
                WorkerSettings.from_env({key: "1"})


if __name__ == "__main__":
    unittest.main()
