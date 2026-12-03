# Notices

A notice board for the studio. Faculty post a short notice and choose how long it stays up; everyone signed in reads the current notices; a daily schedule clears the expired ones; every new notice is announced as a `notices.posted` event that other extensions can subscribe to.

| Who | Page | Needs |
|---|---|---|
| Everyone signed in | **Notices** (`/notices`) | `shell.navigate` |
| Faculty, on the same page | the **Post a notice** form and **Remove** buttons | `labs.publish` |

It is one of the three first-party extensions; [docs/EXTENSIONS_GUIDE.md](../../docs/EXTENSIONS_GUIDE.md) walks through all of them. This one shows a page that **changes with the reader's permissions**, a **schedule**, and **publishing an event**.

## Run it

```bash
cargo test -p notices
cargo run -p studio-extension --bin studio-fake-host -- extensions/notices/plugin.json --persona faculty -- cargo run -p notices
```

Open `http://127.0.0.1:8790/api/ext/notices/notices`, post a notice, then run the daily clean-up by hand and list the events the extension published:

```bash
curl -X POST http://127.0.0.1:8790/fake/schedules/remove_expired
curl http://127.0.0.1:8790/fake/events
```

## The code, file by file

### `plugin.json`

One page for everyone (`shell.navigate`) and two form routes for faculty: `POST /notices` posts and `POST /remove` removes, both guarded by `labs.publish`. The `remove_expired` schedule runs at 01:00 every day, in the studio's time zone, and is delivered to `/schedules/remove-expired`. Publishing `notices.posted` needs no permission, because an extension may publish only events that start with its own id. `people.list_users` lets it show who posted a notice.

### `src/main.rs`

`studio_extension::extension::run(manifest, router)`: read the credentials, add `/healthz` and `/plugin.json`, listen on port 8812.

### `src/lib.rs`

- `board` renders the page for whoever asks. `caller.holds("labs.publish")` decides whether the form and the Remove buttons appear. The host has already checked `shell.navigate`; holding `labs.publish` too is what the request token says, so the extension never guesses roles.
- `post_notice` looks up the poster's name once, checks the draft with the pure `notice::compose`, saves it under the store lock, then publishes `notices.posted`. A failed announcement is logged; the notice stays posted.
- `remove_notice` lets the poster, or anyone whose persona is `admin`, remove a notice.
- `remove_expired` is the schedule. Schedules arrive exactly like webhooks, signed with the installation's secret and typed `schedule.remove_expired`, so the same `extension.receive` verifies them.

### `src/notice.rs`

The rules: a notice has text of 1 to 500 characters and shows for 1, 3, 7, 14 or 28 days or until removed; the newest 50 are kept; expired notices are not shown even before the nightly clean-up removes them. Unit tests cover each rule.

### `src/store.rs`

All notices live under one key, `notices`, as a JSON list.

### `src/pages.rs`

The board: the post form (with the common choice, one week, already selected), the current notices with who posted them and until when, and an empty state that says what to do next for each kind of reader. Line breaks in a notice are kept with `white-space: pre-line`; text is always escaped.

### `tests/fake_host.rs`

Posts, shows, announces and removes a notice through the fake host, explains an empty notice, runs the schedule, and refuses a schedule signed with another secret.
