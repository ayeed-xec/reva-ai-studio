import json

from js import XMLHttpRequest

LAB = "{lab_code}"
TOKENS = "/api/gateway/tokens"
MODELS = "/api/gateway/v1/models"
CHAT = "/api/gateway/v1/chat/completions"

_session = {}


class _Ended(Exception):
    pass


def _call(method, url, body=None, token=None):
    request = XMLHttpRequest.new()
    request.open(method, url, False)
    request.setRequestHeader("Content-Type", "application/json")
    if token:
        request.setRequestHeader("Authorization", "Bearer " + token)
    request.send(None if body is None else json.dumps(body))
    if token and request.status == 401:
        raise _Ended()
    reply = json.loads(request.responseText or "{}")
    if request.status >= 400:
        error = reply.get("error")
        message = error.get("message") if isinstance(error, dict) else reply.get("message")
        raise RuntimeError(message or f"The class model could not answer (status {request.status}). Try again.")
    return reply


def _connect():
    if "token" not in _session:
        models = _call("GET", MODELS).get("data") or []
        if not models:
            raise RuntimeError("The class model is not running right now. Try again later, or tell your faculty.")
        _session["model"] = models[0]["id"]
        _session["token"] = _call("POST", TOKENS, {"lab_id": LAB})["secret"]
    return _session["token"]


def chat(messages, max_tokens=None):
    for _ in range(2):
        token = _connect()
        body = {"model": _session["model"], "messages": messages}
        if max_tokens:
            body["max_tokens"] = max_tokens
        try:
            reply = _call("POST", CHAT, body, token)
        except _Ended:
            _session.clear()
            continue
        return reply["choices"][0]["message"]["content"]
    raise RuntimeError("The class model did not accept this notebook. Reopen the lab and run this cell again.")


def ask(prompt):
    return chat([{"role": "user", "content": prompt}])
