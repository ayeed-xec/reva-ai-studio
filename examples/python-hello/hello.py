import html
from pathlib import Path

from studio_extension import Extension

extension = Extension.from_environment(Path(__file__).with_name("plugin.json"))


def labs_published() -> int:
    entry = extension.host.get_value("labs_published")
    return entry["value"] if entry else 0


def greeting_for(request) -> str:
    person = extension.host.get_user(request.context.user_id)
    return f"Hello, {person['display_name']}"


@extension.route("GET", "/greeting")
def greeting(request):
    return {"message": greeting_for(request), "labs_published": labs_published()}


@extension.page("/hello")
def hello_page(request):
    return (
        "<!doctype html><html lang=\"en\"><title>Hello</title>"
        f"<h1>{html.escape(greeting_for(request))}</h1>"
        f"<p>Labs published since this extension was installed: {labs_published()}</p></html>"
    )


@extension.event("labs.published")
def count_published_lab(delivery):
    extension.host.put_value("labs_published", labs_published() + 1)


if __name__ == "__main__":
    extension.serve()
