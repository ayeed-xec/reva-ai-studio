# Events

An extension subscribes to events by listing their types in its manifest's `webhook.events`. Each delivery's `data` holds the fields below. Ids are UUIDs; times are RFC 3339 in UTC. An extension ignores fields it does not know, since adding a field is not a protocol change.

The host delivers an event only when the installation's approved host permissions include the permission named in the table, so an extension cannot learn through events what it could not read through the API.

## Events from core plugins

| Type | Published when | Permission needed | `data` |
|---|---|---|---|
| `labs.lab_published` | A faculty member publishes a version of a lab. | `labs.open` | `lab_id`, `version` (integer), `title` |
| `grading.submission_graded` | A grading run scores a submission. | `grading.review` | `submission_id`, `lab_id`, `student_id`, `score` (number), `max_score` (number) |
| `labs.class_slot_reserved` | A class slot is reserved for a lab. | `labs.open` | Fixed by WP-21 |
| `notebooks.notebook_started` | A notebook server starts. | `labs.open` | Fixed by WP-23 |
| `notebooks.notebook_stopped` | A notebook server stops. | `labs.open` | Fixed by WP-23 |
| `people.grant_approved` | An admin approves a compute grant. | `people.approve_request` | Fixed by WP-32 |
| `people.grant_exhausted` | A grant's hours are used up. | `people.approve_request` | Fixed by WP-32 |
| `booking.booking_confirmed` | A GPU booking is confirmed. | `booking.manage` | Fixed by WP-31 |
| `booking.booking_completed` | A GPU booking ends and its hours are charged. | `booking.manage` | Fixed by WP-31 |
| `booking.slice_reclaimed` | A slice is reclaimed from an idle or absent holder. | `booking.manage` | Fixed by WP-31 |
| `finetune.run_finished` | A fine-tune run ends. | `finetune.run` | Fixed by WP-44 |
| `monitoring.alert_firing` | A monitoring alert starts firing. | `monitoring.view` | Fixed by WP-40 |

"Fixed by" names the work package that sets the fields when its plugin starts publishing the event. Until then the type is reserved and nothing is delivered for it. The two events with fields listed are a commitment for WP-21 and WP-24.

## Events from extensions

An extension publishes events through the host API under its own id, such as `lab-feedback.form_closed`. Another extension subscribes to them by type like any other event; the publisher's `data` is its own contract with its subscribers.

## Callbacks

`schedule.fired` is never listed in `webhook.events`. It is delivered to a callback's path when a schedule the extension created fires, with `data` holding `schedule_id`, `callback` (the callback's name) and `payload` (the object given when the schedule was created, or `{}`).
