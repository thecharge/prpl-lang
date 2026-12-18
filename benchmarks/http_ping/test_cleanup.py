"""Verify cleanup while the load client still shares the server's network namespace."""

import subprocess
from contextlib import ExitStack
from run import IMAGE, POD, command, remove_trial_containers


def start(resources, network):
    container = command(*POD, "-d", "--network=" + network, IMAGE, "sleep", "60")
    resources.callback(command, "podman", "rm", "-f", "--time=0", "--ignore", container)
    return container


def exists(container):
    status = subprocess.run(["podman", "container", "exists", container]).returncode
    if status not in (0, 1):
        raise RuntimeError(f"Could not inspect test container {container}")
    return status == 0


def main():
    with ExitStack() as resources:
        sentinel = start(resources, "none")
        server = start(resources, "none")
        client = start(resources, "container:" + server)
        remove_trial_containers(client, server)
        assert not exists(client) and not exists(server)
        remove_trial_containers(client, server)
        assert exists(sentinel)


if __name__ == "__main__":
    main()
