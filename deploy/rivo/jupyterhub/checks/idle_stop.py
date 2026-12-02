import argparse
import time

from hub import Hub

parser = argparse.ArgumentParser(description="Start a notebook server and wait for the idle culler to stop it.")
parser.add_argument("--token-file", required=True)
parser.add_argument("--user", default="idleprobe")
parser.add_argument("--within", type=int, required=True)
arguments = parser.parse_args()

hub = Hub(arguments.token_file)
hub.ensure_user(arguments.user)
hub.start(arguments.user, {"memory_mib": 512}, within=180)
started = time.monotonic()
hub.wait(arguments.user, arguments.within, lambda server: server is None, "stopped by the idle culler")
print(f"the idle culler stopped the server of {arguments.user} after {round(time.monotonic() - started)} s")
