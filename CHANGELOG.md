# Changelog

Every change that reaches `main` is listed here under the release that first ships it. Pull request numbers refer to `ayeed-xec/reva-ai-studio`. How to upgrade is in [docs/RUNBOOK.md](docs/RUNBOOK.md) section 6.

## Unreleased

### Students

- **A notebook page that looks like Colab**: browser notebooks open straight into the lab's notebook in the studio's colours, with a slim toolbar (**Run all**, **Restart**, **Add code**, **Add text**), no menu bar or launcher, and the file browser folded away. Python starts by itself, so **Select Kernel** no longer appears on open or after Save, and the page says **Starting Python in your browser…** until Python is ready, then shows the runtime and Python's state. RUNBOOK 11.10.
- **Submit my work from the notebook**: the notebook page saves the notebook and submits it to grading in one press. Downloading the `.ipynb` and uploading it stays available as **Upload a file instead**.
- **Choose where a notebook runs**: on labs whose faculty allow it, students pick **This browser (CPU)** or a **GPU pool**, sized from the class GPU shares. The GPU is only for their own assigned lab notebooks, counts against a daily allowance (**GPU minutes a day for each student**, 30 by default, reset at midnight India time), and is greyed out with the reason when the allowance is used, no share is free, or no JupyterHub is set up (**GPU notebooks aren't set up yet**, as on rivo today). Faculty set a lab version to **Students choose** (runtime `either`); training-slice labs cannot be (migration 0068).
- **The notebook page looks like part of the studio**:
  - JupyterLab's left icon strip, status bar and toolbar are gone. Cells are cards in the studio's style, with a run button in the gutter and a hover toolbar to move or delete a cell.
  - The studio header above the notebook shows the machine, whether Python is ready, and **Saved 10 s ago**.
  - The studio's own toolbar runs JupyterLab: **Run cell**, **Run all**, **Interrupt**, **Restart**, **+ Code**, **+ Text**, **Save**, **Download .ipynb**, **Download .py** and **Shortcuts**. The notebook autosaves every 30 seconds.
  - RUNBOOK 11.10.
- **Choose a machine like Colab's Change runtime type**:
  - **Machine** opens a dialog listing **CPU (runs in your browser)**, **CPU server** with its memory, and each kind of class GPU share with its GPU memory and whether one is free now. It also shows the GPU minutes left today.
  - Each closed machine says why: the lab is browser-only, server notebooks aren't set up, today's minutes are used, every share is busy, or it isn't the student's lab.
  - The choice is remembered for each lab. The lab's own setting still wins, and the server checks the choice again on **Start**.
  - A CPU server uses no GPU minutes.
  - This replaces the two-option picker.
- **A lab panel beside the notebook**, with four tabs:
  - **Lab**: the objective and steps, the due date, points and the latest grading result, which refreshes while grading runs.
  - **Datasets**: every file under `datasets/`, with **Copy path** and a preview of the first rows of a CSV.
  - **Contents**: the headings in text cells.
  - **Ask AI**: under a cell that stopped with an error, **Explain this error** and **Hint** send only that cell and its traceback to the class model, in tutor mode and against the student's chat budget. Hidden checks and solutions are never sent.
- **Fine-tuning is off for students**: students no longer hold `finetune.run`, so Fine-tune leaves their menu and the class fine-tune endpoints refuse them. Faculty and researchers keep it. Giving it back to a student will need the faculty's and an administrator's approval (migration 0066).
: students no longer hold `finetune.run`, so Fine-tune leaves their menu and the class fine-tune endpoints refuse them. Faculty and researchers keep it. Giving it back to a student will need the faculty's and an administrator's approval (migration 0066).

### Faculty

- **Administrators see batch names in grading and fine-tuning**: the grading review pages and the class fine-tuning panel asked for the batches the person teaches, which administrators are refused (403), so batch names and the lab-window batch list were missing. Anyone who manages batches now gets every batch, as the lab pages already did. When no batch exists at all, the lab pages tell administrators to create one instead of saying they teach none.
- **Cluster console Storage loads**: the page lists volume claims across the cluster, which the studio's cluster role did not allow (502). `reva-studio-console-cluster-read` now reads `persistentvolumeclaims` cluster-wide, and the readiness panel checks it. Load `deploy/cluster/rancher/studio-roles.yaml` again.
- **Notebooks in the browser run Python again**: browser notebooks stayed blank because the security policy blocked JupyterLite's own start-up script and its settings code, and the Python kernel then tried to fetch `comm` from pypi.org. The notebook pages now allow their own inline scripts by hash and `'unsafe-eval'` (notebook pages only), and the release bundles the `comm` wheel, so the kernel needs no outside host.
- **Staff can open their trial notebooks**: administrators and faculty now hold `notebooks.open`, so **Open the student notebook** on a lab trial opens instead of saying they have no access (migration 0065).
- **Try a lab before assigning it**: faculty and administrators press **Try this lab** on a library lab (`/teaching/library/<id>`) or on a lab version before or after publishing. The starter notebook opens in their own notebook, on the server or in the browser exactly as students get it, with only the files students get. The solution runs against the hidden checks with the studio's grader (the `[grading]` runner, 120-second limit), and the page shows pass or fail for each check with its marks, why it failed, and the printed output and errors of each cell. Trials are stored apart from grades (`labs_trials`), so they never reach student grades, insights or batch reports. The library History tab and the lab page record who ran each trial and when (migration 0059). RUNBOOK 11.9.
- **Edit library labs and see their history**: faculty and administrators edit a library lab such as C01 from its page; saving adds the next library version and never changes earlier ones. A new History tab lists every upload, edit, restore, hide and show with who did it, their role and when, the changed details, and the files added, removed or changed, with a line diff for the starter notebook only; solutions and hidden checks are named, never shown. Any older version can be restored, and the restore is recorded as its own change (migration 0057, new permission `labs.edit_library` for faculty and admins).

### For every role

- **Server notebooks get only student files**: the notebook hub mounts a lab for a student without `checks.py` and `solution.ipynb`, as browser notebooks already did, and rebuilds its copy when a draft's files change. The isolation check in CI now puts both files in the test bundle and fails if either reaches `/srv/lab`. Reinstall the hub configuration (`deploy/rivo/jupyterhub/install.sh`) and restart `jupyterhub` to apply it.
- **Chat keeps your chats**: Chat saves a conversation after its first answer and after every answer that follows, and lists your 50 latest under **Earlier chats** so you can open one and carry on. Only you see your chats (`/api/chat/conversations`, migration 0063). **New chat** starts a fresh one. A suggested question is asked as soon as you press it, the message box stays at the bottom of the screen, and your questions sit on the right.
- **Chat says how it teaches**: a chip on the conversation says **Tutor mode** with its strictness for students or **Direct answers** for staff and researchers (`/api/chat/teaching`). The tutor puts the key idea, definitions, a worked example and common mistakes in labelled blocks and always closes with a prediction question (migration 0063 updates the tutor prompts). The student subtitle names the class model, for example **Ask the class model (Llama 3.2 1B) anything about your course.**, and no longer mentions access keys.
- **Researchers start on a researcher model** in Chat and the Playground when one is served.
- **Class model limits count Chat**: the **Last 24 hours** panel adds a **Chat (no class)** row and a **Total**, so questions asked on the Chat page are no longer missing from the figures (`chat` on `/api/gateway/usage`). The models table shows each model's real tier, **Student** or **Researcher**, from `/api/chat/models`. The settings panel says what a slot is.
- **Limits no longer shows dead gateway fields**: the student in-flight and token caps on **Limits** were never enforced; they are hidden (still kept and sent back unchanged) and a **Class model requests** panel links to **Class model limits**, where the real caps live.
- **Batch usage counts only the batch's students**: a teacher's **Batch usage** no longer adds the teacher's own or other staff's tokens, and a teacher with no batch sees **You do not teach a batch yet** instead of everyone's figures (`scope` on `/api/gateway/usage/report`).
- **The Playground says its limits**: the limits that apply to you, including caps an administrator set for you, appear beside **Run** (`/api/gateway/playground-limits`).
- **Datasets storage lists everyone**: Datasets usage lists every person who may keep datasets, at 0 bytes until they add one, and a single file may be no larger than the space you have left. Sharing choices are **Private (only me)**, **Shared with everyone at REVA** and **AI Lab library**. **Add a dataset** asks where the files are (this computer, OneDrive or Kaggle), and the Kaggle connection is folded away until you open it.
- **Ask for GPU time offers only shares that can be booked** (`/api/booking/sizes`, new permission `booking.see_sizes` for every base role).
- **Insights counts sign-ins that have ended** (a new `auth_sign_ins` record, filled from existing sessions), labels each weekly summary as a **Complete week** with its dates, shows **Working out the figures** until the first refresh finishes, has **Download this view (PDF)** (the browser's print to PDF), and lets managers tick **Email me each weekly summary** (`/api/insights/summary-mail`, notification message `insights.weekly_summary`). Migration 0064.
- **Menu and page names agree**: every page heading is now its menu name (Labs is **Build and publish labs**, Grading is **Grade work**, Monitoring and alerts is **GPU overview**, GPU allocation is **GPU bookings**, Waiting training jobs is **Training queue**, Model gateway is **Class model limits**, Model catalogue is **Models people can use**, My experiments is **Training jobs**, Request GPU hours is **Ask for GPU time**, Notebooks is **My notebooks**, Platform settings is **Limits**, Notification templates is **Notification messages**, Notification log is **Sent notifications**, Models is **Available models**, Endorse GPU hours is **GPU time requests** with a **Support this request** button). **My usage** sits under AI tools, **Token usage** and **Token budgets** under GPUs and models, and **Insights** in a new **Reports** group, so no stray AI, Administration or Insights groups appear after Settings. The breadcrumb no longer repeats a name, and each menu link has its own icon. Students find **Fine-tune a model** and **Ask for GPU time** under Learn, and Home's research block is called **Your projects**.
- **GPU shares**: every page says **GPU share (48 GB)** instead of slice, MIG slice or GPU unit, and names the share (R1, R2, R3) on bookings, the holder desk, fine-tuning and the GPU overview cards (`/api/monitoring/overview` devices carry a `share` name from `[booking] slices`). Researchers and admins both say **Whole-GPU time**.
- **Usage charts you can read**: My usage, Token usage and a person's usage show input and output tokens stacked on one axis with a legend. Insights uses the same chart: active people, sign-ins and new people, GPU-hours (now its own chart, so counts and hours no longer share an axis) and grades by week. Ranges under 14 days draw bars. Days without use are hatched and named in a **No use on these days** note instead of a falling line. Ticks are whole numbers, axis labels have room and use body text colour, and short token counts drop a trailing ".0" (2 K, not 2.0 K).
- **Home figures and alerts agree with the GPU overview**: **GPUs right now** counts a GPU or GPU share as in use when someone holds it or a model is served on it, from `/api/monitoring/overview`, for example **2 of 6 in use (2 serving models) · 4 free**, instead of guessing from activity above 5%. `/api/monitoring/alerts` now also lists what the cluster's alert sender (Alertmanager) is firing, without the always-firing Watchdog (`cluster`, and `cluster_problem` when it cannot be read). Home and the GPU overview show one line such as **1 warning: GPU temperature on worker-1 GPU 0 → Open alerts**, and the Alerts card and panel list cluster alerts with their severity.
- **Studio at a glance**: people with Insights get a Home block with active people, sign-ins, GPU-hours and model requests for the last 7 days, and a link that opens Insights on the weekly summary (`/insights?tab=summary`).
- **Ask before changes that are hard to undo**: a new confirmation dialog (`ConfirmButton` in `ui/Dialog.tsx`) asks first and says what happens before: disabling a person, turning a model off for the gateway, hiding a library lab from faculty, turning lending between pools on or off, and removing someone from a lab's teaching team.
- **People, roles**: choosing a role no longer saves on the spot. A dialog names the role the person loses and what the new one gives, and nothing changes on Cancel. Your own role and the only administrator's role are locked, and the server refuses a change to your own role (`changing_your_own_role`). You are never offered Disable on your own row. **Management** is in the role list and in **What each role means**.
- **Lab files**: removing a file from a lab version shows **Undo** for 10 seconds, which puts the file back.
- **Refused and switched-off pages explain themselves**: a page a role does not include says so in words for that role, and only students are told to ask their faculty member. A page whose feature is off says it is turned off, and administrators get a link to Studio settings, Features (`/api/shell/nav` lists such plugins under `off`). The help contact from Administration shows inside every refused and empty state, and the admin **Set up a class** guide gains a fifth step, **Fill in the help contact**. Access keys shows a refusal once instead of twice.
- **Teachers without a batch**: Home, Build and publish labs, My batches and Grade work show one state, **You are not in a batch yet**, with **Ask the AI Lab to add you**. It sends a prefilled message that administrators see under **Teachers without a batch** in Requests to approve, where they mark it added or close it (`/api/people/batch-requests`, migration 0060). An administrator with no batch sees **Create a batch** instead.
- **GPU hours in plain words**: Home's **My GPU time** says **No GPU hours** with a link to ask when nothing was granted, and **None left** only after hours were used. Researchers with no hours see one first step on Home and Book a GPU, **You need GPU hours before you can book**, instead of the three-step list and "0 min". Requests from people without a batch go straight to the administrators: the server no longer waits for a teacher's support for them (`needs_support` on each request), and Requests to approve marks them **Asked the AI Lab directly**. Students are not offered Book a GPU from Ask for GPU time.
- **Pages speak to the person reading them**: Home, Book a GPU, Datasets, Playground, Access keys, Available models and Chat word their empty states and captions for students, staff or researchers.
- **My notebooks** lists each lab you saved a notebook version of, with the lab, when you last saved, how many versions are kept, **Open** and **Compare** (your last two saves) (`/api/notebooks/mine`).
- **Fine-tune a model**: when the class pool is not set up, students see that on the page and **New run** is turned off, and Home leaves out the fine-tune card for anyone who has nowhere to run. Researchers without a booking still get the form with aiDAPTIV when it is on, and Standard says it needs a booking.
- **Requests to approve**: each section says how many requests are waiting in its heading and has one line when nothing is waiting.
- **GPU bookings**: **Drift** is now **Unbooked use found**, **Apply time rules now** is **End expired bookings now** (with a tooltip saying what it does), **Check against the cluster** is **Compare with what is running**, and "not compared yet" is said once.
- **More access for the roles that need it**: faculty and administrators get the Playground and Access keys (`gateway.use`), and researchers can read What's built (`releases.view`) (migration 0061). Faculty keep Student notebooks and Batch usage through their batches.
- **Datasets page loads again**: the web asked for `/api/datasets` while the plugin serves its list at `/api/datasets/datasets`, so the page said it could not be loaded. The web and the API document now use the plugin's address, a host test checks that every plugin address in the API document is served, and the Kaggle panel says Kaggle is not switched on instead of showing an error when the kaggle plugin is off.
- **Plain words instead of configuration keys**: settings, connections, feature cards, sign-in, Datasets, Models, GPU bookings and the GPU overview no longer name `studio.toml` or its keys; they say **the server configuration file (ask IT to change it)**. Each **Always on** card says why that feature cannot be turned off.
- **What's new**: the menu link and page are now called **What's new**. People who are not administrators see the latest two releases and what each lets them do, without work package numbers; administrators still see the whole release plan.
- **Signing out**: the page now says **You are signed out**, returns to Home's address and the browser tab reads **Sign in · REVA AI Studio**.
- **My notifications, Delivery**: a card says whether email and Teams work on this server and has **Send me a test**, which sends one message at once by the channel you chose, even in quiet hours (`POST /api/notifications/test`, `email_ready` on `/api/notifications/preferences`). Teams is only offered when a Teams channel is set up.
- **New notifications**: a confirmed GPU booking, a finished or failed fine-tune run, a dataset that is copied and ready, and an answer to a dataset storage request now send a message, with default wording an administrator can change in Notification messages (migration 0062).
- **Tables on phones**: a table with more than four columns shows each row as a card below the small-screen width, with every value labelled by its column, so People, the audit log, Sent notifications and the other wide tables no longer scroll sideways at 375 pixels. The People role legend wraps to the screen.
- **One way to write dates**: dates read **5 Dec 2026** and dates with a time **5 Dec 2026, 10:32**, always in India time, on every page that showed a browser-formatted date (People, Access keys, Token budgets, usage, GPU usage, the cluster console, fine-tuning, notifications, datasets, models, grading, Insights and Kaggle).
- **Lab library**: the lab id has its own grey column, Year, Track and Domain sit under **More filters** (open when one is in use), and the Status column appears only when a lab is planned or hidden.
- **Insights** writes roles as words (Student, Administrator), counts in the singular when there is one, and explains what a pseudonym is and that it stays the same across tables.

### Admin

- **Studio settings, Sign-in** says whether the saved settings differ from the ones in force (`differs` on the draft), and the **Set up a class** guide on Home gains a sixth step, **Name an emergency administrator**, instead of a warning on the settings page.
- **Cluster console**: a practice-mode banner says nothing is changed on the cluster; tabs are grouped into Health, Models, Storage, Sessions and History; images show a short name with the full digest on hover; system spaces fold under **Show system spaces**; the access area links to People; and a missing cluster permission is said in plain words with the raw error under **Details** (`cluster_permission`).
- **Audit log**: a **What happened** column describes each call in words (`summary` on each entry), with the method, address and request id in a detail row. Sign-ins now record who signed in, refused calls from people who were not signed in are hidden unless **Show refused calls from people who were not signed in** is ticked (`anonymous_refusals`), and an **Area** filter narrows the log to one part of the studio (`area`).
- **Notification messages and Sent notifications** name each message in words, such as **Grade released**, with its topic id in grey.
- **Email is not set up**: Home warns administrators when the server cannot send email, with a link to Sent notifications.
- **Administration, Connections**: a saved connection is checked and then used at once, with no restart. This covers the Rancher cluster, both model routers, Prometheus, Alertmanager and Hugging Face, address and token. An address or token that does not answer is refused and the studio keeps the connection it had; a request already running finishes on the old one. Each switch is written to the audit log as `SWAP`. The restart panel is gone from the page.
- **Monitoring and alerts, GPU usage by person**: GPU-hours per person by whole GPU, MIG slice and aiDAPTIV for the last 7 or 30 days, this term or chosen dates, from the studio's own booking and fine-tuning records, with a day or week chart, a CSV export that is written to the audit log, and a 10-day Prometheus panel of GPU use the studio did not start (migration 0053, new permission `monitoring.view_usage` for admins).
- **Model-call traces in Langfuse**: every chat turn, playground, lab and access-key request and embedding call is sent as one trace to a self-hosted Langfuse, with the studio's user id (never an e-mail address or name), role, batch, model, router tier, prompt and answer tokens, latency, time to first token, outcome and error, and the prompt and answer text unless `capture_content = false`. Set it up in `[telemetry.langfuse]` in `studio.toml` (`enabled`, `host`, `public_key`, `secret_key_file`, `sample_rate`, `capture_content`). Traces are sent in batches from a bounded queue over OTLP; when Langfuse is slow or down they are dropped and counted in `studio_langfuse_dropped_total`, and chat is never slowed or failed.
- **Langfuse card in Connections**: administrators set the Langfuse address, project keys (the secret key is stored encrypted and never shown), share of calls to send and whether prompt and answer text is kept, check the keys, and see how many traces were dropped. Changes apply at once, with no restart, and win over `[telemetry.langfuse]` in `studio.toml`.

- **Insights** for management: active people by day, week and month, new people, weekly retention, sign-ins and GPU-hours; top users by chat turns, tokens, GPU-hours, labs completed and fine-tune runs; students' lab starts, completions, time on task, abandoned labs, chat use by programme and grades by week; faculty's labs, edits, assignments, class bookings and engagement per batch; researchers' GPU, bookings, fine-tune runs, datasets and models; AI requests, tokens, p50 and p95 latency, error rate, attachments and a peak-hours heatmap per model; and a weekly summary written by `Qwen3.8-27B-FP8` from totals only. Every table exports CSV. Figures come from rollup tables refreshed every 15 minutes (migration 0056, new role **Management**, new permissions `insights.view` and `insights.view_people`; people show by pseudonym without the second). RUNBOOK 11.7.
- **Langfuse on the cluster**: Helm values for Langfuse (chart 2.3.2) in `reva-observability`, with PostgreSQL, ClickHouse, Valkey and an S3 store on `longhorn`, no GPU, sign-up and phoning home off, and secrets made on the cluster. Install, upgrade, backup and rollback steps and the IT and MiPhi checklist are in `deploy/langfuse/README.md`. Not applied: the operator installs it after approval.

- **Library datasets in one press**: **Administration, Lab library, Add every lab's datasets**, and **Add this lab's datasets** on a library lab's page, add each lab's declared dataset to the dataset library as a Shared (REVA) dataset with its licence and slug, keeping the file names the notebooks read (such as `ai4i2020.csv`). A dataset already there is skipped; a failed download names the dataset and says why. Each addition is in the audit log and in `datasets_audit` as `imported`. New `[datasets] library_source` says where the `dataset-{slug}-v1.zip` files are (migration 0067). RUNBOOK 9.10.
- **Browser notebooks see their datasets**: a lab that runs in the browser now lists and serves its declared dataset and the ones the student added under `datasets/<slug>/`, and `~` is the notebook folder, so `Path.home() / "datasets" / ...` finds them, as C01 expects. Only datasets the person may see are served, and never `checks.py` or `solution.ipynb`. Above the new **Datasets in browser notebooks** limit on **Administration, Features** (200 MB by default) the lab page says the lab needs a server notebook.

### Fixes


- **Notebooks**: a published lab now opens with its notebook and files. The notebook looked for them under the lab id with hyphens, while uploads are stored without, so every student saw an empty folder holding only `reva.py`.
- **Queue**: a job is handed to the cluster only if its time limit ends before the next booked GPU session that needs a share, so a 72-hour job admitted at 07:59 no longer holds a share through three days of bookings (audit H-BK4). The job board says the job waits for that.
- **Booking**: a session is marked started, and charged, only once its pod is `Running`. Before that the booking says the session is waiting for a free GPU share and is not charged; a session that never ran before the booking ended is charged nothing (audit H-BK2). A session pod that fails, finishes or loses its node mid-booking is deleted and started again by the booking clock, and the minutes it was down are not charged. **Start session** replaces a failed pod instead of doing nothing (H-BK5). Migration 0052 adds three columns to `booking_bookings`.
- **Booking**: a booking is refused when the GPU shares bookings can use at that time are all taken, counting live pods outside bookings (a research model, a stray pod, a queued job) as well as other bookings; check-in waits, uncharged, while such a pod holds the share. Before, a third booking on `worker-1` was confirmed and its session sat `Pending` (audit H-BK1).
- **Fine-tuning**: starting a run creates its job before it closes the booking's session, so a run the cluster refuses no longer leaves the holder with neither a session nor a run (audit M-FT2). A run whose pod is still `Pending` after 30 minutes fails with a message saying it never got its GPU or storage, and a run still `Pending` when the booking ends says it never started, instead of "Stopped because the booking ended" (M-FT1).
- Migration `0050_monitoring_gpu_usage` is renumbered to `0053_monitoring_gpu_usage`. It shared version 50 with `0050_chat_research_models`, so every database test and every fresh migration failed with a duplicate `_sqlx_migrations` key. Neither is on the live host yet. Chat teaching mode uses 0054 and chat attachments 0055.

- **Cluster console, readiness**: **Ready to leave practice mode?** now checks every cluster right the model and serving steps use (29 checks, up from 15), including `get customresourcedefinitions`, `list services`, PVC and PV reads, `cacheservers` and the deletes that replacing an engine needs. `deploy/cluster/rancher/studio-roles.yaml` and RUNBOOK 9.13 list the same set.
- **Cluster console, Model files and serving**: a missing `pods/log` right no longer breaks the Model files page or every model and serving preview. Folder checks say **Log not readable (permission)** and downloads say so in their note. A missing `get customresourcedefinitions` right no longer stops the Model serving page: it lists the engines and marks the add-on check **Unknown**.
- **Cluster console, Hugging Face downloads**: the saved token goes into a secret made for that one download, which is deleted when the download ends. The shared `reva-hf-token` secret is no longer written, so delete it on the cluster (RUNBOOK 9.13). A download can name its own token secret only if the name starts with `hf-`, so no other secret in `reva-inference` reaches a helper. Downloads arrive in a hidden `.partial` folder and take their name only when complete, so a failed download no longer looks ready, and a retry resumes it instead of being refused.
- **Chat** respects the Model catalogue: a model an admin turned off, or a researcher's private model, no longer shows in the Chat picker and is refused if asked for by name. Before, Chat read the routers directly and skipped the gateway's off-list.
- **People, Requests** no longer shows "The requests could not be loaded" when the `models` plugin is off and a role still grants `models.review`. The researcher model section is left out instead. Removing the orphan `models.*` and `kaggle.*` grants from the live roles is still an operator task (audit fix #16).

- **Cluster console, Add a model**: the wizard's main button is now **Review download**, and **Next: wait for the files** appears only after a download was actually sent. Before, the main button moved on without downloading anything, which is why a Hugging Face model never appeared. In practice mode the wizard says that nothing was sent.
- **Cluster console, practice mode**: every console page shows a **Console practice mode (console actions only)** bar, which says that fine-tuning, bookings and the queue are not covered and start real jobs. Change reviews say that none of the listed effects happen. The Files, Check and upload copy texts no longer promise results that practice mode never delivers. Model files opens the download review next to its form.

## v1.0.0-rc.1 (not tagged yet)

Changes since v0.4.0. The live host still runs v0.4.0, so all of them reach it at once. The upgrade applies database migrations 0034 to 0058 (table at the end). Reinstalling v0.4.0 alone does not undo it: follow RUNBOOK 6.1.

### For every role

- The navigation is grouped by task, and each role has a home page that shows what needs them (#84).
- Student wording across the pages, per-namespace GPU reads, monitoring placement, embedding models and the gateway usage label (#88).

### Admin

- **Administration, Features**: switch plugins on and off and set their policies without editing files. Dataset sharing, storage per role and OneDrive import are set here too (migration 0040).
- **Monitoring**: GPU monitoring is rebuilt around memory totals, who holds each GPU, and node RAM and CPU (#86).
- **Model gateway**: every model call is metered. There are token usage reports and daily or monthly budgets per role, batch or person (#91, migration 0046). Embedding calls go through the gateway too, and an admin can turn a model off (EMB-1, migration 0041).
- **Cluster console**: add a model from Hugging Face or upload one from the admin's computer. It is copied to every server of a tier and checked, then served by replacing an engine's model or by adding an engine (#92, #95, migration 0048). The overview's **Ready to leave practice mode?** panel checks the helper image, cluster rights, `data_dir` and the upload folder.
- **Studio keys**: the rights the live Rancher key holds are recorded (#89).
- The emergency administrator account `studio.emergency` is marked as such in the database (migration 0034).

### Faculty

- **Lab library**: upload a lab bundle, browse the library, and copy a lab into a class (migration 0039).
- **Notebook versions**: student lab notebooks keep earlier versions, taken by hand, on submit, when a session ends and before a restore (migration 0037).

### Student

- **Datasets**: a personal dataset library, **Add to notebook**, and **Import from OneDrive** (DS-1, migration 0038).
- **Kaggle**: connect your own Kaggle account, import Kaggle datasets, and run a lab notebook on your own Kaggle GPU (#85, migration 0042).
- In the class pool, students fine-tune models during lab windows (migration 0044 updates the role description).

### Researcher

- **My models**: add a model, test it privately on a booking, and share it after an admin approves (#90, migration 0045).
- **aiDAPTIV sessions**: a capacity view, and aiDAPTIV sessions started from a booking (#87, AID-1, migration 0043).
- **aiDAPTIV fine-tuning runs**: guided LoRA or full fine-tunes on MiPhi's aiDAPTIV engine, queued through Kueue, with progress read from the log (#93, AID-2, migration 0047).
- **Datasets on the GPU cluster**: every dataset version is copied to the cluster by short Jobs, and shared datasets to aiDAPTIV too. rivo needs no NFS mount (#94, DS-2, migration 0049).
- **Chat and Available models** list the researcher-tier models next to the student ones, each marked with its tier, for researchers and admins (people holding `gateway.use_research_models`). Chat meters a researcher model's answers on the researcher tier and refuses one to anyone else with 403. The Researcher role gains `chat.use` and the Admin role gains `gateway.use_research_models` (migration 0050).
- **Chat attachments**: a chat message can carry up to five files (ten per conversation): PDF, PNG, JPEG, WebP, Excel (.xlsx), CSV and PowerPoint (.pptx), up to 20 MB each. The server detects the type from the content, keeps the file in the blob store for 24 hours and sends the model the text of each PDF page, each sheet as a bounded Markdown table with a numeric summary, each slide with its speaker notes, and the images. Images reach only models listed in `[inference] vision_models` (or `[inference.researcher] vision_models`); a text-only model gets the text and a notice that the images were left out. Encrypted PDFs, zip bombs, macros and external links are refused or ignored (migration 0055).
- **Chat answers render as a textbook**: Markdown with KaTeX maths, highlighted code with a copy button, tables with CSV download, Mermaid diagrams and line charts with SVG and PNG download (charts also CSV), definition, theorem, example, warning and key-idea callouts, and prediction questions where a student picks an answer, says how sure they are and commits before the answer shows. Raw HTML, remote images and links other than http, https and mailto are never rendered (migration 0058).
- **Chat teaching mode**: Chat sends a system prompt chosen on the server. Students get a tutor that explains the concept, guides step by step, gives hints before answers, ends with a check question and works a similar example instead of solving a submitted assignment. Faculty, researchers and admins (holders of `labs.create` or `gateway.use_research_models`) get direct answers. Batch teachers and admins set the tutor of each batch to relaxed, standard or strict on its batch page; a student in several batches gets the strictest. The prompts are rows of `chat_prompts`, and every prompt forbids revealing lab solutions or hidden checks (migration 0054).

### Hardening

- SEC-2 closes the open security review findings ([docs/SECURITY_REVIEW.md](docs/SECURITY_REVIEW.md)).
- Grant charges are kept in parts, one per request they draw on (migration 0035). Queue admission takes a lease, so two servers cannot admit the same job (migration 0036).
- WP-50 load test report ([docs/LOAD_TEST_REPORT.md](docs/LOAD_TEST_REPORT.md)). The 300-user run against the live host is still to be done on rc.1.
- FIX-1 v1.0 polish: an undeclared permission, OneDrive disconnect, stale documents, and navigation smoke tests.

### Configuration

[deploy/rivo/studio.toml.live.example](deploy/rivo/studio.toml.live.example) is the live host's file for rc.1. The sections that are new or changed since v0.4.0 are `[datasets]`, `[models]`, `[kaggle]`, `[booking.aidaptiv]`, `[finetune.aidaptiv]`, `[clusterops]` (`dry_run_only`, `session_host`, `gpu_namespaces` under `[compute]`) and `[clusterops.serving]`. `studio-server --check-config` must pass before the restart.

### Database migrations

| Migration | What it adds | Notes for the upgrade |
|---|---|---|
| 0034_emergency_account | Marks the emergency administrator account | Updates one row |
| 0035_grant_charge_parts | Grant charges in parts | Splits every existing charge once |
| 0036_queue_admission_lease | Queue admission lease | New table |
| 0037_notebooks_versions | Notebook versions | New tables |
| 0038_datasets | Datasets, versions and their audit | New tables |
| 0039_lab_library | Lab library | New tables |
| 0040_feature_switches | Feature switches and the history of changes | New tables |
| 0041_gateway_embeddings | Embedding calls in the gateway, models turned off | Adds a column with a default to `gateway_usage` |
| 0042_kaggle | Kaggle accounts, imports and runs | New tables, new allowed dataset origin |
| 0043_booking_aidaptiv | aiDAPTIV sessions on bookings | New table |
| 0044_student_role_wording | Student role description | Updates one row |
| 0045_models | Researchers' models, engines and share requests | New tables |
| 0046_gateway_usage_budgets | Usage source on every gateway call, daily totals, budgets | Rewrites every row of `gateway_usage` and fills `gateway_usage_daily` from it. The only migration whose time grows with the data |
| 0047_finetune_aidaptiv | aiDAPTIV engine on fine-tune runs, one offload drive per run | New enum values and one permission row |
| 0048_clusterops_model_uploads | Console model uploads and copies | New tables |
| 0049_dataset_syncs | Dataset copies to the cluster and to aiDAPTIV | New tables. The first time anyone opens the Datasets page, a copy of every existing version is queued |
| 0050_chat_research_models | `chat.use` for Researcher, `gateway.use_research_models` for Admin | Two permission rows |
| 0052_booking_session_health | Booking start and charge only once the pod runs | Three new columns on `booking_bookings` |
| 0053_monitoring_gpu_usage | GPU usage by person | New permission `monitoring.view_usage` for admins |
| 0054_chat_teaching | Chat system prompts and each batch's tutor strictness | New tables, four prompt rows |
| 0055_chat_attachments | Files attached to chat messages, kept 24 hours | New table |
| 0056_insights | Insights role and daily activity tables | New role, new tables |
| 0057_library_lab_history | History and visibility of library lab versions | New enum, columns and table |
| 0058_chat_textbook_blocks | Formatting guide for textbook blocks in every chat prompt | Updates four prompt rows |
