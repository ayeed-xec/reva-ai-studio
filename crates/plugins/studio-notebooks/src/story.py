import ast
import base64
import contextlib
import inspect
import io
import json
import math
import os
import sys
import traceback

os.environ.setdefault("MPLBACKEND", "AGG")

CELL = "<your code>"
MOST_ROWS = 20
MOST_COLUMNS = 20
LONGEST_TEXT = 20_000

names = {"__name__": "__main__", "__builtins__": __builtins__}


class Printed(io.TextIOBase):
    def __init__(self, send, stream):
        self.send = send
        self.stream = stream
        self.left = LONGEST_TEXT

    def writable(self):
        return True

    def write(self, text):
        if self.left > 0 and text:
            shown = text[: self.left]
            self.left -= len(shown)
            if self.left == 0:
                shown += "\n… the rest was too long to show"
            self.send({"kind": "text", "stream": self.stream, "text": shown})
        return len(text)


def plain(value):
    if isinstance(value, float):
        return "" if math.isnan(value) else f"{value:,.4g}" if abs(value) < 1000 else f"{value:,.0f}"
    text = str(value)
    return text.removesuffix(" 00:00:00")


def table(value):
    frame = value.to_frame() if type(value).__name__ == "Series" else value
    shown = frame.iloc[:MOST_ROWS, :MOST_COLUMNS]
    return {
        "kind": "table",
        "columns": [str(column) for column in shown.columns],
        "index": [plain(label) for label in shown.index],
        "rows": [[plain(item) for item in row] for row in shown.itertuples(index=False, name=None)],
        "total_rows": int(frame.shape[0]),
        "total_columns": int(frame.shape[1]),
    }


def figures(send):
    pyplot = sys.modules.get("matplotlib.pyplot")
    if pyplot is None:
        return 0
    numbers = pyplot.get_fignums()
    for number in numbers:
        figure = pyplot.figure(number)
        titles = [axes.get_title() for axes in figure.axes if axes.get_title()]
        picture = io.BytesIO()
        figure.savefig(picture, format="png", dpi=144, bbox_inches="tight", facecolor="white")
        send({
            "kind": "image",
            "data": base64.b64encode(picture.getvalue()).decode(),
            "title": "; ".join(titles),
        })
    pyplot.close("all")
    return len(numbers)


def show(value, send):
    if hasattr(value, "reva_output"):
        send(value.reva_output())
    elif type(value).__name__ in ("DataFrame", "Series") and hasattr(value, "iloc"):
        send(table(value))
    else:
        send({"kind": "text", "stream": "stdout", "text": repr(value)[:LONGEST_TEXT] + "\n"})


def split(code):
    flags = ast.PyCF_ALLOW_TOP_LEVEL_AWAIT
    tree = compile(code, CELL, "exec", flags | ast.PyCF_ONLY_AST)
    if tree.body and isinstance(tree.body[-1], ast.Expr) and not code.rstrip().endswith(";"):
        last = ast.Expression(tree.body.pop().value)
        return compile(tree, CELL, "exec", flags), compile(last, CELL, "eval", flags)
    return compile(tree, CELL, "exec", flags), None


async def finish(code):
    value = eval(code, names)
    return await value if code.co_flags & inspect.CO_COROUTINE else value


def problem(error):
    lines = [frame.lineno for frame in traceback.extract_tb(error.__traceback__) if frame.filename == CELL]
    line = error.lineno if isinstance(error, SyntaxError) else lines[0] if lines else None
    frames = [f"line {number}" for number in lines]
    return {
        "kind": "error",
        "name": type(error).__name__,
        "message": error.msg if isinstance(error, SyntaxError) else str(error),
        "line": line,
        "traceback": frames + [f"{type(error).__name__}: {error}"],
    }


async def run(code, emit):
    def send(output):
        emit(json.dumps(output))

    def display(*values):
        for value in values:
            show(value, send)

    names["display"] = display
    pyplot_shown = []
    try:
        if "matplotlib" in code or "matplotlib.pyplot" in sys.modules:
            import matplotlib.pyplot as pyplot

            pyplot.show = lambda *args, **kwargs: pyplot_shown.append(figures(send))
        with contextlib.redirect_stdout(Printed(send, "stdout")), contextlib.redirect_stderr(Printed(send, "stderr")):
            body, last = split(code)
            await finish(body)
            value = None if last is None else await finish(last)
            drawn = figures(send)
            if value is not None and not drawn:
                show(value, send)
    except BaseException as error:
        send(problem(error))


def check(code):
    try:
        with contextlib.redirect_stdout(io.StringIO()):
            exec(compile(code, "<check>", "exec"), dict(names))
    except AssertionError as error:
        return json.dumps({"passed": False, "message": str(error) or "Not quite yet."})
    except Exception as error:
        return json.dumps({"passed": False, "message": f"{type(error).__name__}: {error}"})
    return json.dumps({"passed": True, "message": ""})


def call(name, values):
    answer = names[name](**json.loads(values))
    answer = answer.tolist() if hasattr(answer, "tolist") else list(answer)
    return json.dumps([float(value) for value in answer])
