# Load test report (WP-50)

**Result: passed.** A class of 60 and a class of 300 used the live studio at rivo.race.reva.edu.in at the same time. All 3,600 chat questions were answered, and 95 % of answers arrived within 0.60 seconds. The target was 30 seconds and at least 95 % success.

## What was tested

| Item | Value |
|---|---|
| When | 3 December 2026: class of 60 at 21:00 IST, class of 300 at 21:12 IST |
| Where | rivo.race.reva.edu.in, release v0.4.0, through nginx and the real MiPhi student model |
| Model | Llama-3.2-1B-Instruct on worker-2 GPU1 (whole RTX PRO 6000, 96 GB), vLLM with LMCache |
| Students | 300 local test accounts `load-student-001` to `load-student-300`, student role |
| Each student | signs in, then asks one chat question every 60 seconds for 10 rounds |
| Arrival | the class of 60 joins over 60 seconds; the class of 300 joins over 120 seconds |
| Tool | `tools/load` (`studio-load`), scenarios `tools/load/scenarios/class-60.toml` and `class-300.toml` |
| Pass rule | answer time p95 under 30 s and at least 95 % success, as set in the build plan |

## Results

| Class | Flow | Requests | Success | p50 | p95 |
|---|---|---|---|---|---|
| 60 | Sign-in | 60 | 100 % | 0.05 s | 0.05 s |
| 60 | Chat | 600 | 100 % | 0.34 s | 0.54 s |
| 300 | Sign-in | 300 | 100 % | 0.05 s | 0.05 s |
| 300 | Chat | 3,000 | 100 % | 0.37 s | 0.60 s |

The chat times are time to the first answer token, measured from the student's side.

## GPU during the test

These figures are for worker-2 GPU1, from the cluster's DCGM metrics, between 21:00 and 21:26 IST.

| Measure | Value |
|---|---|
| Busiest moment | 66 % of the GPU's compute |
| Average over the window | 38 % |
| Memory held | 88 GB (vLLM reserves 90 % of the GPU up front, whatever the load) |
| Highest power | 245 W |
| Highest temperature | 87 °C |

**What this means**
- **Headroom.** Answer times barely changed between 60 and 300 students, so the student model has headroom well beyond one large class.
- **Memory.** The 88 GB is a reservation, not use. The model needs about 28 GB at its current limits (40 conversations of up to 16,384 tokens).
- **Smaller slice.** The model could therefore run on a 48 GB MIG half of the GPU. On half the compute, answers at a 300-student peak should still come well within the 30-second target, but that is an estimate: re-run this test after any such change.
- **Temperature.** 87 °C is close to the card's limit. IT should check worker-2's airflow before the first full-day lab.

## Not covered

- **Lab flow.** Notebooks, lab submissions and GPU fine-tuning runs were not part of this run (`Lab flow: not requested`). Class fine-tuning is limited by the class GPU pool, which is not enabled yet. When it is, run the lab flow with the pool's own limits.
- **Queue wait.** The gateway queue never filled, so queue wait was not measured.
- **Single sign-on.** The test used local accounts, so single sign-on was not tested.

## How to run it again

1. Follow `tools/load/README.md`.
2. Create the test accounts as local accounts in `studio.toml`, each with its own password file.
3. Run the two scenarios in a quiet hour.
4. Afterwards, delete the accounts. On 4 December 2026 the 300 accounts were removed:
   - from `studio.toml`, with a backup of the config;
   - from the database, by deleting their users, which also removes their sessions and roles, with a database dump taken first;
   - along with their password files.

   Their sign-ins and chats stay in the audit log as history.
