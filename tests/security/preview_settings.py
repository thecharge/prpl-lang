"""Check both local launchers with inert tools and a private settings file."""

from pathlib import Path
import os
import shutil
import subprocess
import tempfile


def verify_preview_settings(root):
    with tempfile.TemporaryDirectory() as temp:
        repo = Path(temp)
        tools = repo / "scripts"
        tools.mkdir()
        for name in ("dev_pages.sh", "dev_ide.sh", "preview_settings.sh"):
            shutil.copy2(root / "scripts" / name, tools)
        (repo / ".env").write_text(
            'PRPL_IDE_PORT="8234"\nPRPL_PAGES_PORT=8123\n'
            'RUSTC_WRAPPER=untrusted\nPRPL_IDE_BINARY_DIR=untrusted\n'
            'PYTHONPATH=untrusted\nCOMPOSE_FILE=untrusted\n'
        )
        for tool in ("cargo", "docker", "python3"):
            stub = tools / tool
            stub.write_text(
                '#!/bin/sh\n'
                'test -z "$RUSTC_WRAPPER$PYTHONPATH$COMPOSE_FILE" || exit 10\n'
                'test "$PRPL_IDE_BINARY_DIR" != untrusted || exit 11\n'
                'case "$1" in\n'
                '  -) echo "$3" ;;\n'
                '  compose) test "$2" = --env-file && test "$3" = /dev/null || exit 12\n'
                '           echo "$PRPL_IDE_PORT" ;;\n'
                'esac\n'
            )
            stub.chmod(0o700)
        for surface, port in (("pages", "8123"), ("ide", "8234")):
            command = [tools / f"dev_{surface}.sh"]
            if surface == "pages":
                command.append("--print-port")
            env = {"PATH": f"{tools}:{os.defpath}"}
            for args, expected in (([], port), ([], "8345"), (["--port", "8456"], "8456")):
                output = subprocess.check_output([*command, *args], env=env, cwd=repo, text=True)
                assert output.splitlines()[-1] == expected, output
                env[f"PRPL_{surface.upper()}_PORT"] = "8345"
