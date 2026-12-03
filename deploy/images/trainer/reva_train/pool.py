import argparse
import json
import os
import signal
import subprocess
import sys
import time
from pathlib import Path

TICK_SECONDS = 2
HEARTBEAT = "heartbeat"
STALE_SECONDS = 180
STOP_GRACE_SECONDS = 60
REPORT_LIMIT = 4096
TIME_LIMIT_CODE = 124
STOPPED_CODE = 143


def parse(argv):
    parser = argparse.ArgumentParser(prog="reva_train.pool")
    commands = parser.add_subparsers(dest="command", required=True)
    serve = commands.add_parser("serve")
    serve.add_argument("--inbox", required=True)
    serve.add_argument("--budget-mib", type=int, required=True)
    serve.add_argument("--prefetch", nargs="*", default=[])
    submit = commands.add_parser("submit")
    submit.add_argument("--inbox", required=True)
    submit.add_argument("--run", required=True)
    submit.add_argument("--minutes", type=int, required=True)
    submit.add_argument("--output", required=True)
    submit.add_argument("trainer", nargs=argparse.REMAINDER)
    return parser.parse_args(argv)


def write_atomically(path, text):
    partial = path.with_name(path.name + ".partial")
    partial.write_text(text)
    partial.replace(path)


def cap_of(arguments):
    if "--memory-cap-mib" in arguments:
        return int(arguments[arguments.index("--memory-cap-mib") + 1])
    return 0


def prefetch(models):
    try:
        from huggingface_hub import snapshot_download
    except ImportError:
        return
    for model in models:
        try:
            snapshot_download(model)
            print(f"pool: {model} is in the model cache", flush=True)
        except Exception as error:
            print(f"pool: {model} could not be fetched yet ({error})", flush=True)


class Runner:
    def __init__(self, inbox, budget_mib):
        self.inbox = inbox
        self.budget_mib = budget_mib
        self.running = {}

    def used_mib(self):
        return sum(run["cap"] for run in self.running.values())

    def start_waiting(self):
        for request_file in sorted(self.inbox.glob("*.request"), key=lambda path: path.stat().st_mtime):
            run = request_file.stem
            if run in self.running or (self.inbox / f"{run}.exit").exists():
                continue
            if (self.inbox / f"{run}.stop").exists():
                write_atomically(self.inbox / f"{run}.exit", json.dumps({"code": STOPPED_CODE}))
                request_file.unlink(missing_ok=True)
                continue
            request = json.loads(request_file.read_text())
            cap = cap_of(request["args"])
            if self.running and self.used_mib() + cap > self.budget_mib:
                continue
            output = Path(request["output"])
            output.mkdir(parents=True, exist_ok=True)
            log = (output / "train.log").open("ab")
            process = subprocess.Popen(
                [sys.executable, "-m", "reva_train", *request["args"]],
                stdout=log,
                stderr=subprocess.STDOUT,
                start_new_session=True,
            )
            self.running[run] = {
                "process": process,
                "cap": cap,
                "deadline": time.monotonic() + request["minutes"] * 60,
                "ended_by": None,
                "signalled_at": None,
            }
            print(f"pool: started {run} with a {cap} MiB cap", flush=True)

    def end(self, run, entry, reason):
        if entry["signalled_at"] is None:
            entry["ended_by"] = reason
            entry["signalled_at"] = time.monotonic()
            entry["process"].terminate()
        elif time.monotonic() - entry["signalled_at"] > STOP_GRACE_SECONDS:
            entry["process"].kill()

    def watch(self):
        for run, entry in list(self.running.items()):
            if (self.inbox / f"{run}.stop").exists():
                self.end(run, entry, "stopped")
            elif time.monotonic() >= entry["deadline"]:
                self.end(run, entry, "time")
            code = entry["process"].poll()
            if code is None:
                continue
            if entry["ended_by"] == "time":
                code = TIME_LIMIT_CODE
            elif entry["ended_by"] == "stopped":
                code = STOPPED_CODE
            write_atomically(self.inbox / f"{run}.exit", json.dumps({"code": code}))
            for leftover in (f"{run}.request", f"{run}.stop"):
                (self.inbox / leftover).unlink(missing_ok=True)
            del self.running[run]
            print(f"pool: {run} ended with code {code}", flush=True)

    def beat(self):
        write_atomically(self.inbox / HEARTBEAT, str(time.time()))


def serve(arguments):
    inbox = Path(arguments.inbox)
    inbox.mkdir(parents=True, exist_ok=True)
    runner = Runner(inbox, arguments.budget_mib)
    runner.beat()
    prefetch(arguments.prefetch)
    while True:
        runner.beat()
        runner.watch()
        runner.start_waiting()
        time.sleep(TICK_SECONDS)


def dataset_from_environment(output):
    parts = sorted(key for key in os.environ if key.startswith("REVA_DATASET_PART_"))
    if parts:
        (output / "dataset.jsonl").write_text("".join(os.environ[key] for key in parts))


def fitted(report):
    text = json.dumps(report)
    while len(text.encode()) > REPORT_LIMIT and report.get("loss"):
        report["loss"] = report["loss"][::2]
        text = json.dumps(report)
    if len(text.encode()) > REPORT_LIMIT:
        report.pop("sample", None)
        text = json.dumps(report)[:REPORT_LIMIT]
    return text


def outcome(output, code):
    report_file = output / "report.json"
    report = json.loads(report_file.read_text()) if report_file.exists() else {}
    if code == TIME_LIMIT_CODE:
        report.setdefault("error", "the run reached its time limit before it finished")
    elif code == STOPPED_CODE:
        report.setdefault("error", "the run was stopped")
    elif code != 0:
        report.setdefault("error", f"the trainer exited with code {code}; train.log in the run folder has the details")
    return report


def finish(report, failed):
    target = Path(os.environ.get("REVA_TERMINATION_LOG", "/dev/termination-log"))
    try:
        target.write_text(fitted(report))
    except OSError as error:
        print(f"pool: the report could not be handed back ({error})", flush=True)
    print(json.dumps(report), flush=True)
    return 1 if failed else 0


def heartbeat_age(inbox):
    try:
        return time.time() - float((inbox / HEARTBEAT).read_text())
    except (OSError, ValueError):
        return float("inf")


def submit(arguments):
    inbox = Path(arguments.inbox)
    output = Path(arguments.output)
    output.mkdir(parents=True, exist_ok=True)
    dataset_from_environment(output)
    trainer = arguments.trainer[1:] if arguments.trainer[:1] == ["--"] else arguments.trainer
    request = {"run": arguments.run, "minutes": arguments.minutes, "output": str(output), "args": trainer}
    write_atomically(inbox / f"{arguments.run}.request", json.dumps(request))
    stop = inbox / f"{arguments.run}.stop"
    signal.signal(signal.SIGTERM, lambda *_: stop.write_text("stop"))
    exit_file = inbox / f"{arguments.run}.exit"
    while not exit_file.exists():
        if heartbeat_age(inbox) > STALE_SECONDS:
            stop.write_text("stop")
            return finish({"error": "the class GPU stopped answering, so the run did not finish; start it again"}, True)
        time.sleep(TICK_SECONDS)
    code = json.loads(exit_file.read_text())["code"]
    exit_file.unlink(missing_ok=True)
    return finish(outcome(output, code), code != 0)


def main(argv):
    arguments = parse(argv)
    if arguments.command == "serve":
        return serve(arguments)
    return submit(arguments)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
