"""Exercise the API and proxy settings independently of the host environment."""

import os
from pathlib import Path
import runpy
import unittest
from unittest.mock import patch


class ServiceSettings(unittest.TestCase):
    def test_api_uses_explicit_settings_and_scrubs_children(self):
        values = {
            "PRPL_BIN": "candidate",
            "PRPL_IDE_MAX_WORKERS": "2",
            "PRPL_IDE_ALLOWED_ORIGINS": "Example.test, localhost,",
            "PRPL_IDE_HOST": "localhost",
            "PRPL_IDE_PORT": "8888",
            "PRPL_REGISTRY_TOKEN": "private",
            "PRPL_VM_SANDBOX": "0",
            "PATH": "/usr/bin",
        }
        with patch.dict(os.environ, values, clear=True):
            api = runpy.run_path("ide/vm-api/api_config.py")
            self.assertEqual(api["listen_address"](), ("localhost", 8888))
            self.assertEqual(api["PRPL_BIN"], "candidate")
            self.assertEqual(api["MAX_CONCURRENT_WORKERS"], 2)
            self.assertEqual(api["ALLOWED_ORIGIN_HOSTS"], {"example.test", "localhost"})
            self.assertEqual(api["sandbox_env"](), {
                "PATH": "/usr/bin", "PRPL_VM_SANDBOX": "1", "LANG": "C.UTF-8"
            })

    def test_proxy_reads_site_and_upstream(self):
        values = {
            "PRPL_SITE_DIR": "site",
            "PRPL_API_UPSTREAM": "http://localhost:9000/",
            "PRPL_WEB_HOST": "localhost",
            "PRPL_WEB_PORT": "8082",
        }
        with patch.dict(os.environ, values, clear=True):
            proxy = runpy.run_path("ide/web/proxy_config.py")
            self.assertEqual(proxy["listen_address"](), ("localhost", 8082))
            self.assertEqual(proxy["SITE_ROOT"], Path("site").resolve())
            self.assertEqual(proxy["API_UPSTREAM"], "http://localhost:9000")

    def test_invalid_ports_do_not_silently_select_defaults(self):
        for path, key in [
            ("ide/web/proxy_config.py", "PRPL_WEB_PORT"),
            ("ide/vm-api/api_config.py", "PRPL_IDE_PORT"),
        ]:
            with patch.dict(os.environ, {key: "invalid"}, clear=True):
                with self.assertRaises(ValueError):
                    runpy.run_path(path)["listen_address"]()


if __name__ == "__main__":
    unittest.main()
