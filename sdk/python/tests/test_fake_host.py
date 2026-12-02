import json
import re
import threading
import unittest
import urllib.error
import urllib.request
from pathlib import Path
from wsgiref.simple_server import WSGIRequestHandler, make_server

from studio_extension import Extension, FakeHost, HostClient, HostError

SPEC = Path(__file__).resolve().parents[3] / "spec" / "plugin-protocol" / "v1"
MANIFEST = {
    "protocol": "v1",
    "id": "notes",
    "name": "Notes",
    "version": "1.0.0",
    "base_url": "http://127.0.0.1:1",
    "permissions": ["shell.navigate", "people.list_users"],
    "pages": [{"path": "/notes", "label": "Notes", "section": "Extensions", "permission": "shell.navigate"}],
    "routes": [
        {"method": "GET", "path": "/notes/{note_id}", "permission": "shell.navigate"},
        {"method": "GET", "path": "/audit", "permission": "admin.view_audit"},
    ],
    "events": [{"event": "labs.published", "path": "/events"}],
    "schedules": [{"name": "nightly", "cron": "0 2 * * *", "path": "/schedules/nightly"}],
}


class QuietHandler(WSGIRequestHandler):
    def log_message(self, *args):
        pass


def fetch(url: str, method: str = "GET", body: bytes | None = None) -> tuple[int, bytes]:
    try:
        with urllib.request.urlopen(urllib.request.Request(url, method=method, data=body), timeout=10) as answer:
            return answer.status, answer.read()
    except urllib.error.HTTPError as error:
        with error:
            return error.code, error.read()


class FakeHostRoundTrip(unittest.TestCase):
    def setUp(self):
        self.host = FakeHost(MANIFEST, port=0).start()
        self.addCleanup(self.host.stop)
        self.client = HostClient(self.host.url, self.host.installation_token)
        self.extension = Extension(MANIFEST, self.client, self.host.webhook_secret)
        self.received = []

        @self.extension.route("GET", "/notes/{note_id}")
        def note(request):
            return {"note": request.params["note_id"], "persona": request.context.persona}

        @self.extension.page("/notes")
        def notes_page(request):
            return "<h1>Notes</h1>"

        @self.extension.event("labs.published")
        def lab_published(delivery):
            self.received.append(delivery.data)

        @self.extension.schedule("nightly")
        def nightly(delivery):
            self.received.append(delivery.type)

        server = make_server("127.0.0.1", 0, self.extension, handler_class=QuietHandler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.host.base_url = f"http://127.0.0.1:{server.server_port}"

    def test_proxied_route_reaches_the_handler_with_a_verified_caller(self):
        status, body = fetch(f"{self.host.url}/api/ext/notes/notes/n1")
        self.assertEqual(status, 200)
        self.assertEqual(json.loads(body), {"note": "n1", "persona": "student"})

    def test_page_is_served_as_html(self):
        status, body = fetch(f"{self.host.url}/api/ext/notes/notes")
        self.assertEqual((status, body), (200, b"<h1>Notes</h1>"))

    def test_extension_refuses_a_request_that_did_not_come_through_the_host(self):
        status, body = fetch(f"{self.host.base_url}/notes/n1")
        self.assertEqual((status, json.loads(body)["code"]), (401, "invalid_request_token"))

    def test_host_refuses_a_route_whose_permission_was_not_approved(self):
        status, _ = fetch(f"{self.host.url}/api/ext/notes/audit")
        self.assertEqual(status, 403)

    def test_event_and_schedule_deliveries_are_verified_and_handled_once(self):
        self.assertEqual(self.host.deliver("labs.published", {"title": "Tokenisers"}), 200)
        self.assertEqual(self.host.trigger("nightly"), 200)
        self.assertEqual(self.received, [{"title": "Tokenisers"}, "schedule.nightly"])

    def test_forged_webhook_is_refused(self):
        self.host.webhook_secret = "not-the-installation-secret"
        self.assertEqual(self.host.deliver("labs.published", {}), 401)
        self.assertEqual(self.received, [])

    def test_client_reaches_every_host_endpoint(self):
        self.assertIsNone(self.client.get_value("count"))
        self.assertEqual(self.client.put_value("count", 3)["value"], 3)
        self.assertEqual(self.client.get_value("count")["value"], 3)
        self.client.delete_value("count")
        self.assertIsNone(self.client.get_value("count"))
        self.client.publish_event("notes.saved", {"note": "n1"})
        self.assertEqual(self.host.published[0]["type"], "notes.saved")
        self.assertEqual(self.client.get_user(self.host.user["id"])["display_name"], "Asha Rao")
        self.assertEqual(self.client.get_health()["installation_id"], self.host.installation_id)
        self.assertEqual(self.client.get_signing_keys()["keys"][0]["crv"], "Ed25519")

    def test_client_reports_the_hosts_reason_for_a_refusal(self):
        with self.assertRaises(HostError) as refused:
            self.client.publish_event("labs.published", {})
        self.assertEqual(refused.exception.code, "event_outside_namespace")

    def test_down_extension_answers_unavailable(self):
        self.host.base_url = "http://127.0.0.1:1"
        status, body = fetch(f"{self.host.url}/api/ext/notes/notes/n1")
        self.assertEqual((status, json.loads(body)["code"]), (503, "extension_unavailable"))

    def test_client_has_a_method_for_every_openapi_operation(self):
        document = json.loads((SPEC / "openapi.json").read_text())
        operations = [op["operationId"] for item in document["paths"].values() for op in item.values() if isinstance(op, dict) and "operationId" in op]
        for operation in operations:
            self.assertTrue(hasattr(HostClient, re.sub(r"(?<!^)(?=[A-Z])", "_", operation).lower()), operation)


if __name__ == "__main__":
    unittest.main()
