from __future__ import annotations

import pytest

from reva_studio import FakeHost, FakeInstallation, HostApiError, HostClient

pytestmark = pytest.mark.anyio


async def test_reports_health_and_the_installation(host: FakeHost) -> None:
    client = HostClient(host.url, host.installation_token)

    health = await client.get_health()
    installation = await client.get_installation()
    await client.aclose()

    assert (health["status"], health["protocol"]) == ("ok", "v1")
    assert installation["extension_id"] == "lab-feedback"


async def test_publishes_its_key_set(host: FakeHost) -> None:
    client = HostClient(host.url, host.installation_token)

    jwks = await client.get_jwks()
    await client.aclose()

    assert [(key["kty"], key["crv"]) for key in jwks["keys"]] == [("OKP", "Ed25519")]


async def test_stores_versioned_entries_and_refuses_a_stale_write(host: FakeHost) -> None:
    client = HostClient(host.url, host.installation_token)

    first = await client.put_kv_entry("lab:one", {"value": {"responses": 1}, "if_version": 0})
    second = await client.put_kv_entry("lab:one", {"value": {"responses": 2}, "if_version": 1})
    with pytest.raises(HostApiError) as stale:
        await client.put_kv_entry("lab:one", {"value": {"responses": 3}, "if_version": 1})
    stored = await client.get_kv_entry("lab:one")
    await client.aclose()

    assert (first["version"], second["version"]) == (1, 2)
    assert (stale.value.status, stale.value.code) == (409, "version_conflict")
    assert stored["value"] == {"responses": 2}


async def test_lists_keys_by_prefix_in_pages(host: FakeHost) -> None:
    client = HostClient(host.url, host.installation_token)
    for key in ("lab:c", "lab:a", "other", "lab:b"):
        await client.put_kv_entry(key, {"value": True})

    first = await client.list_kv_keys(prefix="lab:", limit=2)
    rest = await client.list_kv_keys(prefix="lab:", after=first.get("next_after"))
    await client.delete_kv_entry("lab:a")
    with pytest.raises(HostApiError) as missing:
        await client.get_kv_entry("lab:a")
    await client.aclose()

    assert first == {"keys": ["lab:a", "lab:b"], "next_after": "lab:b"}
    assert rest == {"keys": ["lab:c"]}
    assert missing.value.status == 404


async def test_creates_lists_and_deletes_schedules(host: FakeHost) -> None:
    client = HostClient(host.url, host.installation_token)

    schedule = await client.create_schedule({"callback": "nightly-digest", "cron": "0 2 * * *"})
    listed = await client.list_schedules()
    with pytest.raises(HostApiError) as unknown:
        await client.create_schedule({"callback": "hourly", "delay_seconds": 60})
    await client.delete_schedule(schedule["id"])
    remaining = await client.list_schedules()
    await client.aclose()

    assert [each["id"] for each in listed["schedules"]] == [schedule["id"]]
    assert unknown.value.code == "unknown_callback"
    assert remaining["schedules"] == []


async def test_publishes_events_only_under_the_extension_id(host: FakeHost) -> None:
    client = HostClient(host.url, host.installation_token)

    published = await client.publish_event({"type": "lab-feedback.form_closed", "data": {}})
    with pytest.raises(HostApiError) as foreign:
        await client.publish_event({"type": "labs.lab_published", "data": {}})
    await client.aclose()

    assert published["id"]
    assert foreign.value.status == 422


async def test_refuses_a_wrong_installation_token(host: FakeHost) -> None:
    client = HostClient(host.url, "stolen")

    with pytest.raises(HostApiError) as refused:
        await client.get_health()
    await client.aclose()

    assert (refused.value.status, refused.value.code) == (401, "invalid_installation_token")


async def test_refuses_a_call_outside_the_approved_host_permissions() -> None:
    read_only = FakeHost.start(FakeInstallation("lab-feedback", ("kv.read",), ()))
    client = HostClient(read_only.url, read_only.installation_token)
    try:
        with pytest.raises(HostApiError) as refused:
            await client.put_kv_entry("lab:one", {"value": 1})
    finally:
        await client.aclose()
        read_only.close()

    assert (refused.value.status, refused.value.code) == (403, "host_permission_required")
