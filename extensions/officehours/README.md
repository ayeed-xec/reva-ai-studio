# Office hours

Faculty publish office hours (a date, a start and end time, and a room or meeting link). Students book a free 15-minute time in them and can cancel. Faculty see who is coming. Two students can never hold the same time.

| Who | Page | Needs |
|---|---|---|
| Students | **Office hours** (`/officehours`): book and cancel | `labs.open` |
| Faculty | **My office hours** (`/myhours`): publish, see who is coming, remove | `labs.publish` |

It is one of the three first-party extensions; [docs/EXTENSIONS_GUIDE.md](../../docs/EXTENSIONS_GUIDE.md) walks through all of them. This one shows **several form routes**, **looking up people** for display names, extension settings beyond the protocol's three variables, and keeping a rule (no double booking) safe when two people act at once.

## Run it

```bash
cargo test -p officehours
OFFICEHOURS_UTC_OFFSET=+05:30 cargo run -p studio-extension --bin studio-fake-host -- extensions/officehours/plugin.json --persona faculty -- cargo run -p officehours
```

Open `http://127.0.0.1:8790/api/ext/officehours/myhours` to publish times, then `http://127.0.0.1:8790/api/ext/officehours/officehours` to book one. The fake host has one person, so booking and hosting are done by the same test user.

## The code, file by file

### `plugin.json`

Two pages and four form routes: `POST /book` and `POST /cancel` for students (`labs.open`), `POST /publish` and `POST /withdraw` for faculty (`labs.publish`). Every path is one segment, so a form's relative `action="book"` and the page links resolve the same way whichever page the browser is on. `people.list_users` lets it store the teacher's and the student's names.

### `src/main.rs`

Reads `OFFICEHOURS_UTC_OFFSET` (such as `+05:30`, default UTC): faculty type local times, and the extension stores instants in UTC and shows them back in local time. Then `studio_extension::extension::run`, as in the other extensions, with the offset captured in the router closure.

### `src/lib.rs`

- Each handler takes `Caller(caller)`, which the SDK has already checked against the request token and the permission in `plugin.json`.
- `book` and `publish` look up the person's display name with `extension.host().get_user(...)` once, when the booking or the hours are made, and store it, so showing a page needs no look-ups.
- `App::change` is the one place that writes: it takes the store lock, reads the sessions, drops ended ones, applies one pure change from `hours.rs`, and saves only if the change succeeded. Because every change goes through this lock, two students pressing **Book this time** for the same time at once get one booking and one "That time is not free any more" message.

### `src/hours.rs`

The rules, with `now` passed in: a block is 15 minutes to 4 hours long and starts in the future; it is split into 15-minute spots; a spot is free if nobody holds it and it has not started; a student holds at most one spot per block; only the host or an administrator removes a block. Unit tests cover each rule, including the conversion from India time to UTC.

### `src/store.rs`

Upcoming office hours live under one key, `sessions`. Ended blocks are dropped on every change, which keeps the value small.

### `src/pages.rs`

The student page lists the person's bookings first, each with **Cancel booking**, then every upcoming block with a list of free times and **Book this time**. The faculty page has the publish form, with the next full hour already filled in, and a table per block with a **Who is coming** column. Tables have headers and captions; buttons that repeat on a page carry an `aria-label` that says which block they act on.

### `tests/fake_host.rs`

Publishes hours, books, refuses a second booking, cancels, removes, and explains a block that ends before it starts, all through the fake host. `extensions/real-host.sh` adds the case with two different students and the real studio.
