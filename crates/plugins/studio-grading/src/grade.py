import ast
import builtins
import ctypes
import json
import os
import signal
import sys
import time

import nbformat
from nbclient import NotebookClient
from nbclient.exceptions import CellTimeoutError, DeadKernelError

KERNEL_STOPPED = (
    "The notebook stopped its Python kernel, for example by running out of memory "
    "or calling exit(). Fix that cell, then submit again."
)
NO_CHECKS = (
    "checks.py defines no check_ functions, so nothing could be scored. "
    "Your instructor needs to correct the checks; your work is kept."
)
CHECKS_BROKEN = (
    "checks.py could not be read: {error}. "
    "Your instructor needs to correct the checks; your work is kept."
)
LONGEST_VALUE = 4 * 1024 * 1024
PR_SET_DUMPABLE = 4
AS_JSON = "__import__('json').dumps({name}, default=lambda value: value.tolist())"


def declared_checks(tree):
    checks = []
    for node in tree.body:
        if isinstance(node, ast.FunctionDef) and node.name.startswith("check_"):
            checks.append({"function": node.name, "points": declared_points(node)})
    return checks


def declared_points(function):
    names = [argument.arg for argument in function.args.args]
    defaults = function.args.defaults
    for name, default in zip(names[len(names) - len(defaults):], defaults):
        if name == "points" and isinstance(default, ast.Constant) and isinstance(default.value, int):
            return max(default.value, 0)
    return 1


def defined_by_checks(tree):
    names = set(dir(builtins)) | {"__builtins__"}
    for statement in tree.body:
        if isinstance(statement, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            names.add(statement.name)
            continue
        for node in ast.walk(statement):
            if isinstance(node, ast.Name) and not isinstance(node.ctx, ast.Load):
                names.add(node.id)
            elif isinstance(node, ast.alias):
                names.add((node.asname or node.name).split(".")[0])
    return names


def notebook_names(tree):
    loaded = {
        node.id
        for node in ast.walk(tree)
        if isinstance(node, ast.Name) and isinstance(node.ctx, ast.Load)
    }
    return sorted(loaded - defined_by_checks(tree))


def notebook_value(reply, name):
    try:
        result = reply["content"]["user_expressions"][name]
        text = result["data"]["text/plain"]
        if result["status"] != "ok" or len(text) > LONGEST_VALUE:
            return {}
        return {name: json.loads(ast.literal_eval(text))}
    except Exception:
        return {}


def notebook_values(client, names):
    expressions = {name: AS_JSON.format(name=name) for name in names}
    reply = client.wait_for_reply(
        client.kc.execute("", silent=True, store_history=False, user_expressions=expressions),
        nbformat.v4.new_code_cell(),
    )
    values = {}
    for name in names:
        values.update(notebook_value(reply, name))
    return values


def time_left(deadline):
    remaining = deadline - time.monotonic()
    if remaining <= 0:
        raise CellTimeoutError("the time limit passed between cells")
    return max(1, int(remaining))


def run_notebook(notebook, names, time_limit):
    client = NotebookClient(notebook, kernel_name="python3", allow_errors=True, timeout=1)
    with client.setup_kernel():
        deadline = time.monotonic() + time_limit
        for index, cell in enumerate(notebook.cells):
            client.timeout = time_left(deadline)
            client.execute_cell(cell, index)
        client.timeout = time_left(deadline)
        return notebook_values(client, names)


def run_checks(scope, checks):
    results = []
    for check in checks:
        try:
            scope[check["function"]]()
            passed, message = True, ""
        except BaseException as error:
            passed, message = False, (type(error).__name__ + ": " + str(error)).strip()
        results.append(
            {"name": check["function"][6:], "points": check["points"], "passed": passed, "message": message}
        )
    return results


def stopped(notebook, reason):
    return {
        "outcome": "stopped",
        "executed": None if notebook is None else nbformat.writes(notebook),
        "reason": reason,
    }


def end_every_other_process():
    if os.getpid() != 1:
        return
    try:
        os.kill(-1, signal.SIGKILL)
    except ProcessLookupError:
        pass


def grade(request):
    try:
        tree = ast.parse(request["checks"], filename="checks.py")
    except SyntaxError as error:
        return stopped(None, CHECKS_BROKEN.format(error=error))
    checks = declared_checks(tree)
    if not checks:
        return stopped(None, NO_CHECKS)
    notebook = nbformat.reads(request["notebook"], as_version=4)
    try:
        values = run_notebook(notebook, notebook_names(tree), request["time_limit"])
    except CellTimeoutError:
        return {"outcome": "timed_out", "executed": nbformat.writes(notebook)}
    except DeadKernelError:
        return stopped(notebook, KERNEL_STOPPED)
    finally:
        end_every_other_process()
    try:
        exec(compile(tree, "checks.py", "exec"), values)
    except BaseException as error:
        return stopped(notebook, CHECKS_BROKEN.format(error=error))
    return {"outcome": "checked", "executed": nbformat.writes(notebook), "checks": run_checks(values, checks)}


def main():
    if os.getpid() == 1:
        ctypes.CDLL(None).prctl(PR_SET_DUMPABLE, 0, 0, 0, 0)
    request = json.load(sys.stdin)
    report = os.fdopen(os.dup(sys.stdout.fileno()), "w")
    silence = os.open(os.devnull, os.O_WRONLY)
    os.dup2(silence, sys.stdout.fileno())
    json.dump(grade(request), report)
    report.flush()


main()
