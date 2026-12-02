import ast
import copy
import json
import os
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
NO_REPORT = (
    "The checks ran but did not report their results, which happens when the notebook "
    "replaces Python built-ins such as print. Remove that code, then submit again."
)
CHECKS_BROKEN = (
    "checks.py could not be read: {error}. "
    "Your instructor needs to correct the checks; your work is kept."
)


def declared_checks(source):
    checks = []
    for node in ast.parse(source, filename="checks.py").body:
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


def harness(source, checks, marker):
    return "\n".join(
        [
            "exec(compile({source!r}, 'checks.py', 'exec'))".format(source=source),
            "def _grading_report():",
            "    import json as _json",
            "    _results = []",
            "    for _check in {checks!r}:".format(checks=checks),
            "        _name = _check['function']",
            "        try:",
            "            globals()[_name]()",
            "            _results.append({'name': _name[6:], 'points': _check['points'], 'passed': True, 'message': ''})",
            "        except BaseException as _error:",
            "            _results.append({'name': _name[6:], 'points': _check['points'], 'passed': False,",
            "                             'message': (type(_error).__name__ + ': ' + str(_error)).strip()})",
            "    print({marker!r} + _json.dumps(_results))".format(marker=marker),
            "_grading_report()",
        ]
    )


def reported_checks(cell, marker):
    for output in cell.get("outputs", []):
        if output.get("output_type") != "stream":
            continue
        for line in output.get("text", "").splitlines():
            if line.startswith(marker):
                return json.loads(line[len(marker):])
    return None


def without_checks(notebook):
    executed = copy.deepcopy(notebook)
    executed.cells.pop()
    return nbformat.writes(executed)


def stopped(notebook, reason):
    return {
        "outcome": "stopped",
        "executed": None if notebook is None else without_checks(notebook),
        "reason": reason,
    }


def grade(request):
    try:
        checks = declared_checks(request["checks"])
    except SyntaxError as error:
        return stopped(None, CHECKS_BROKEN.format(error=error))
    if not checks:
        return stopped(None, NO_CHECKS)
    notebook = nbformat.reads(request["notebook"], as_version=4)
    marker = "grading-report-" + os.urandom(16).hex() + ":"
    notebook.cells.append(nbformat.v4.new_code_cell(harness(request["checks"], checks, marker)))
    client = NotebookClient(notebook, kernel_name="python3", allow_errors=True, timeout=1)
    try:
        with client.setup_kernel():
            deadline = time.monotonic() + request["time_limit"]
            for index, cell in enumerate(notebook.cells):
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise CellTimeoutError("the time limit passed between cells")
                client.timeout = max(1, int(remaining))
                client.execute_cell(cell, index)
    except CellTimeoutError:
        return {"outcome": "timed_out", "executed": without_checks(notebook)}
    except DeadKernelError:
        return stopped(notebook, KERNEL_STOPPED)
    results = reported_checks(notebook.cells[-1], marker)
    if results is None:
        return stopped(notebook, NO_REPORT)
    return {"outcome": "checked", "executed": without_checks(notebook), "checks": results}


def main():
    request = json.load(sys.stdin)
    report = os.fdopen(os.dup(sys.stdout.fileno()), "w")
    silence = os.open(os.devnull, os.O_WRONLY)
    os.dup2(silence, sys.stdout.fileno())
    json.dump(grade(request), report)
    report.flush()


main()
