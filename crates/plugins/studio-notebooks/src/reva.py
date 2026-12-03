import json

from js import XMLHttpRequest

LAB = "{lab_code}"
TOKENS = "/api/gateway/tokens"
MODELS = "/api/gateway/v1/models"
CHAT = "/api/gateway/v1/chat/completions"
EMBEDDINGS = "/api/gateway/v1/embeddings"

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
        chat_models = [model["id"] for model in models if model.get("kind", "chat") == "chat"]
        if not chat_models:
            raise RuntimeError("The class model is not running right now. Try again later, or tell your faculty.")
        _session["model"] = chat_models[0]
        _session["embedding_models"] = [model["id"] for model in models if model.get("kind") == "embedding"]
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


def embed(texts):
    single = isinstance(texts, str)
    for _ in range(2):
        token = _connect()
        if not _session["embedding_models"]:
            raise RuntimeError("No embedding model is running right now. Try again later, or tell your faculty.")
        body = {"model": _session["embedding_models"][0], "input": texts}
        try:
            reply = _call("POST", EMBEDDINGS, body, token)
        except _Ended:
            _session.clear()
            continue
        vectors = [item["embedding"] for item in sorted(reply["data"], key=lambda item: item["index"])]
        return vectors[0] if single else vectors
    raise RuntimeError("The embedding model did not accept this notebook. Reopen the lab and run this cell again.")
