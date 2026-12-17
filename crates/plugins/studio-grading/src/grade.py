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
TOO_SLOW = "{name} did not finish within {seconds} seconds, so this check could not be completed. Make it faster, then submit again."
OUT_OF_TIME = "The notebook used its whole time limit before {name} could be checked. Make the notebook faster, then submit again."
FAILED_CALL ="{name} could not be checked: {problem}"
LONGEST_VALUE = 4 * 1024 * 1024
LONGEST_MESSAGE = 1000
CALL_LIMIT = 30
PR_SET_DUMPABLE = 4
PLAIN = (
    "lambda value: "
    "{'columns': [str(column) for column in value.columns], 'dtypes': [str(dtype) for dtype in value.dtypes], "
    "'shape': list(value.shape), 'data': value.to_dict(orient='list')} "
    "if type(value).__name__ == 'DataFrame' "
    "else {'shape': list(value.shape), 'dtype': str(value.dtype), 'data': value.tolist()} "
    "if type(value).__name__ == 'ndarray' "
    "else value.tolist()"
)
CALL = "(lambda arguments: {name}(*arguments[0], **arguments[1]))(__import__('json').loads({arguments!r}))"


class NotebookProblem(Exception):
    pass


class ChecksBroken(Exception):
    pass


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
    names = set(dir(builtins)) | {"__builtins__", "student"}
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


def as_json(source):
    return "__import__('json').dumps(" + source + ", default=" + PLAIN + ")"


def evaluate(client, expressions):
    return client.wait_for_reply(
        client.kc.execute("", silent=True, store_history=False, user_expressions=expressions),
        nbformat.v4.new_code_cell(),
    )


def plain_result(reply, key):
    try:
        result = reply["content"]["user_expressions"][key]
        if result["status"] != "ok":
            return False, "{}: {}".format(result["ename"], result["evalue"])
        text = result["data"]["text/plain"]
        if len(text) > LONGEST_VALUE:
            return False, "it returned more than 4 MB of data"
        return True, json.loads(ast.literal_eval(text))
    except Exception:
        return False, "it did not return plain data such as numbers, text, lists or tables"


def notebook_values(client, names):
    reply = evaluate(client, {name: as_json(name) for name in names})
    values = {}
    for name in names:
        readable, value = plain_result(reply, name)
        if readable:
            values[name] = value
    return values


class Student:
    def __init__(self, client, deadline):
        self.client = client
        self.deadline = deadline

    def call(self, name, *args, **kwargs):
        if not name.isidentifier():
            raise ValueError(f"{name!r} is not the name of a function")
        seconds = min(CALL_LIMIT, int(self.deadline - time.monotonic()))
        if seconds < 1:
            raise NotebookProblem(OUT_OF_TIME.format(name=name))
        call = CALL.format(name=name, arguments=json.dumps([args, kwargs]))
        self.client.timeout = seconds
        try:
            reply = evaluate(self.client, {"result": as_json(call)})
        except DeadKernelError:
            raise NotebookProblem(KERNEL_STOPPED) from None
        if reply is None:
            raise NotebookProblem(TOO_SLOW.format(name=name, seconds=seconds))
        readable, value = plain_result(reply, "result")
        if not readable:
            raise NotebookProblem(FAILED_CALL.format(name=name, problem=value))
        return value


def run_checks(scope, checks):
    results = []
    for check in checks:
        try:
            scope[check["function"]]()
            passed, message = True, ""
        except NotebookProblem as problem:
            passed, message = False, str(problem)
        except BaseException as error:
            passed, message = False, (type(error).__name__ + ": " + str(error)).strip()
        results.append(
            {
                "name": check["function"][6:],
                "points": check["points"],
                "passed": passed,
                "message": message[:LONGEST_MESSAGE],
            }
        )
    return results


def time_left(deadline):
    remaining = deadline - time.monotonic()
    if remaining <= 0:
        raise CellTimeoutError("the time limit passed between cells")
    return max(1, int(remaining))


def run_and_check(notebook, tree, checks, time_limit):
    client = NotebookClient(notebook, kernel_name="python3", allow_errors=True, timeout=1)
    with client.setup_kernel():
        deadline = time.monotonic() + time_limit
        for index, cell in enumerate(notebook.cells):
            client.timeout = time_left(deadline)
            client.execute_cell(cell, index)
        client.timeout = time_left(deadline)
        scope = notebook_values(client, notebook_names(tree))
        scope["student"] = Student(client, deadline)
        client.interrupt_on_timeout = True
        try:
            exec(compile(tree, "checks.py", "exec"), scope)
        except BaseException as error:
            raise ChecksBroken(CHECKS_BROKEN.format(error=error)) from None
        return run_checks(scope, checks)


def stopped(notebook, reason):
    return {
        "outcome": "stopped",
        "executed": None if notebook is None else nbformat.writes(notebook),
        "reason": reason,
    }


def end_every_other_process():
    if 1 not in (os.getpid(), os.getppid()):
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
        results = run_and_check(notebook, tree, checks, request["time_limit"])
    except CellTimeoutError:
        return {"outcome": "timed_out", "executed": nbformat.writes(notebook)}
    except DeadKernelError:
        return stopped(notebook, KERNEL_STOPPED)
    except ChecksBroken as broken:
        return stopped(notebook, str(broken))
    finally:
        end_every_other_process()
    return {"outcome": "checked", "executed": nbformat.writes(notebook), "checks": results}


def main():
    if 1 in (os.getpid(), os.getppid()):
        ctypes.CDLL(None).prctl(PR_SET_DUMPABLE, 0, 0, 0, 0)
    request = json.load(sys.stdin)
    report = os.fdopen(os.dup(sys.stdout.fileno()), "w")
    silence = os.open(os.devnull, os.O_WRONLY)
    os.dup2(silence, sys.stdout.fileno())
    json.dump(grade(request), report)
    report.flush()


main()
