from __future__ import annotations

from pathlib import Path
from typing import TYPE_CHECKING, TypedDict, cast

from starlette.responses import JSONResponse

from reva_studio import DeliveryContext, Extension, HostApiError, Page, Permission, RouteContext, problem

if TYPE_CHECKING:
    from collections.abc import Callable

    from starlette.responses import Response

    from reva_studio import HostClient
    from reva_studio.host_api import JsonValue

GIVE = "lab-feedback.give"
VIEW = "lab-feedback.view"
WRITE_ATTEMPTS = 5
LOWEST_RATING = 1
HIGHEST_RATING = 5
LONGEST_COMMENT = 500
NOT_FOUND = 404
CONFLICT = 409


class Lab(TypedDict):
    """The feedback held for one published lab."""

    lab_id: str
    title: str
    version: int
    responses: int
    rating_total: int
    latest_comment: str | None


class Rating(TypedDict):
    """One student's rating of a lab."""

    rating: int
    comment: str | None


extension = Extension(
    "lab-feedback",
    "Lab feedback",
    "1.0.0",
    description="Students rate each published lab; faculty see how each lab landed.",
    permissions=(
        Permission(GIVE, "Rate a published lab", ("student",)),
        Permission(VIEW, "See the ratings of every lab", ("faculty", "admin")),
    ),
    host_permissions=("kv.read", "kv.write", "labs.open"),
)
extension.page(Page("summary", "Lab feedback", "lab-feedback-summary", VIEW))
extension.module("/ui/summary.js", Path(__file__).parent / "ui" / "summary.js")


def lab_key(lab_id: str) -> str:
    """The store key for a lab's feedback."""
    return f"lab:{lab_id}"


async def update_lab(host: HostClient, lab_id: str, change: Callable[[Lab | None], Lab | None]) -> Lab | None:
    """Apply a change to a lab's feedback, retrying when another write got there first."""
    for _ in range(WRITE_ATTEMPTS):
        try:
            entry = await host.get_kv_entry(lab_key(lab_id))
            current, version = cast("Lab", entry["value"]), entry["version"]
        except HostApiError as error:
            if error.status != NOT_FOUND:
                raise
            current, version = None, 0
        changed = change(current)
        if changed is None:
            return None
        try:
            await host.put_kv_entry(
                lab_key(lab_id), {"value": cast("JsonValue", changed), "if_version": version}
            )
        except HostApiError as error:
            if error.status != CONFLICT:
                raise
        else:
            return changed
    raise RuntimeError(f"Feedback for lab {lab_id} kept changing; gave up after {WRITE_ATTEMPTS} attempts.")


@extension.on("labs.lab_published")
async def open_feedback(context: DeliveryContext) -> None:
    """Start collecting feedback for a newly published lab, keeping any feedback it already has."""
    data = context.delivery.data
    lab_id, title, version = str(data["lab_id"]), str(data["title"]), int(str(data["version"]))

    def publish(current: Lab | None) -> Lab:
        if current is None:
            return Lab(
                lab_id=lab_id, title=title, version=version, responses=0, rating_total=0, latest_comment=None
            )
        return Lab(**{**current, "title": title, "version": max(version, current["version"])})

    await update_lab(context.host, lab_id, publish)


def read_rating(body: object) -> Rating | None:
    """The rating in a request body, or None when it breaks the rules."""
    if not isinstance(body, dict):
        return None
    rating, comment = body.get("rating"), body.get("comment")
    valid_rating = (
        isinstance(rating, int) and not isinstance(rating, bool) and LOWEST_RATING <= rating <= HIGHEST_RATING
    )
    valid_comment = comment is None or (isinstance(comment, str) and len(comment) <= LONGEST_COMMENT)
    if not (valid_rating and valid_comment):
        return None
    return Rating(rating=cast("int", rating), comment=cast("str | None", comment))


def average(lab: Lab) -> float | None:
    """The lab's average rating to one decimal place, or None before the first response."""
    return round(lab["rating_total"] / lab["responses"], 1) if lab["responses"] else None


@extension.route("POST", "/labs/{lab_id}/responses", permission=GIVE)
async def respond(context: RouteContext) -> Response:
    """Record a student's rating of a published lab."""
    try:
        body: object = await context.request.json()
    except ValueError:
        body = None
    rating = read_rating(body)
    if rating is None:
        message = (
            f"Send a rating from 1 to 5 and, if you like, a comment of at most {LONGEST_COMMENT} characters."
        )
        return problem(422, "invalid_response", message)

    def record(current: Lab | None) -> Lab | None:
        if current is None:
            return None
        return Lab(
            **{
                **current,
                "responses": current["responses"] + 1,
                "rating_total": current["rating_total"] + rating["rating"],
                "latest_comment": rating["comment"] or current["latest_comment"],
            }
        )

    lab_id = context.params["lab_id"]
    lab = await update_lab(context.host, lab_id, record)
    if lab is None:
        return problem(
            404, "lab_not_published", f"Lab {lab_id} has not been published, so it cannot be rated yet."
        )
    return JSONResponse(
        {"lab_id": lab_id, "responses": lab["responses"], "average_rating": average(lab)}, status_code=201
    )


@extension.route("GET", "/summary", permission=VIEW)
async def summary(context: RouteContext) -> Response:
    """Every published lab with its number of responses and average rating."""
    keys: list[str] = []
    after: str | None = None
    while True:
        page = await context.host.list_kv_keys(prefix="lab:", after=after)
        keys.extend(page["keys"])
        after = page.get("next_after")
        if after is None:
            break
    labs = [cast("Lab", (await context.host.get_kv_entry(key))["value"]) for key in keys]
    rows = [
        {
            "lab_id": lab["lab_id"],
            "title": lab["title"],
            "version": lab["version"],
            "responses": lab["responses"],
            "average_rating": average(lab),
            "latest_comment": lab["latest_comment"],
        }
        for lab in sorted(labs, key=lambda lab: lab["title"].lower())
    ]
    return JSONResponse({"labs": rows})
