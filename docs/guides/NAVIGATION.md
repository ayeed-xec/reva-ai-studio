# Finding your way around REVA AI Studio

The menu on the left is grouped by what you want to do. You only see the pages your role lets you use, so your menu may be shorter than the ones below. The groups always come in this order: Home, Learn, Teaching, Research, AI tools, People and classes, GPUs and models, Reports, Settings, then Account and help. Each menu link has its own icon, and the heading at the top of each page is the same as its menu link.

Every page also shows where you are at the top, for example **Home / Settings / Studio settings / Sign-in**. A name is not repeated: **Home / Teaching / Lab library**, not **Lab library / Lab library**. Pages that belong together share one menu link and show tabs at the top of the page.

## Home

Home shows what needs you now, not a list of links. Each card says what is waiting and has one button that takes you there.

| Role | What Home shows |
| --- | --- |
| Admin | Requests to approve, GPUs right now (busy or free), alerts, connections and monitoring checks that need fixing, the training queue, and the **Set up a class** steps |
| Faculty | Work to grade, labs to publish, your next class, students' GPU time requests, and the **Run a lab with your class** steps |
| Student | Your labs and when they are due, your GPU time left, your latest grades, and the steps for your next lab |
| Researcher | **Your projects**: your GPU bookings, your training jobs and your fine-tune runs |

Someone with more than one role sees one block per role.

## Admin

| Group | Menu link | What it is for |
| --- | --- | --- |
| People and classes | Requests to approve | GPU time people have asked for |
| | People | Everyone in the studio, their role and their cluster access |
| | Batches | Create a batch, import its students, choose who teaches it |
| | Roles and permissions | What each role may do (advanced) |
| GPUs and models | GPU overview | Each GPU, what runs on it, and alerts |
| | Bookings and queue | Tabs: **GPU bookings** (who holds each GPU share, named R1, R2, R3) and **Training queue** (jobs waiting for a GPU) |
| | Manage models | Tabs: **Models people can use** (turn a model on or off) and **Class model limits** (who goes first, how long answers may be) |
| | Token usage | AI tokens used by role, batch, person and model |
| | Token budgets | Daily and monthly token budgets |
| | Cluster console (advanced) | Servers, spaces, storage, model files and serving, for IT work |
| Reports | Insights | How the studio is used, for management and admins |
| Teaching | Lab library | Tabs: **Browse labs** and **Manage the library** |
| Settings | Studio settings | Tabs: **Limits**, **Features**, **Sign-in**, **Connections** |
| | Notifications | Tabs: **Messages** (what the studio sends) and **Sent** (what went out) |
| | Dataset storage | How much space datasets use |
| | Manage add-ons | Add-ons that add pages to the studio |
| | Audit log | Every change made through the studio |
| Account and help | My notifications, Add-ons, What's built | |

## Faculty

| Group | Menu link | What it is for |
| --- | --- | --- |
| Teaching | My batches | The classes you teach and their students |
| | Lab library | Ready-made labs to copy and adapt |
| | Build and publish labs | Your own labs: edit them and publish them to a batch |
| | Grade work | Submissions to check, scores to change, grades to release |
| | Student notebooks | Saved versions of your students' notebooks |
| | GPU time requests | Students asking for GPU time, waiting for you to agree |
| | Batch usage | AI tokens your students used |
| AI tools | Chat, Playground, Available models, Access keys, My usage | |
| Account and help | My notifications, Add-ons, What's built | |

## Student

| Group | Menu link | What it is for |
| --- | --- | --- |
| Learn | My labs | Labs published to your batch |
| | My grades | Hand in your work and read the feedback |
| | My notebooks | Your lab notebooks |
| | Datasets | Data you can use in your labs |
| | Fine-tune a model | Train a model on your data, when your class has a fine-tune pool |
| | Ask for GPU time | Ask for GPU hours for a project |
| AI tools | Chat, Playground, Available models, Access keys | |
| Account and help | My notifications, Add-ons, What's built | |

## Researcher

| Group | Menu link | What it is for |
| --- | --- | --- |
| Research | Book a GPU | Your research hours and the times you can book |
| | Training jobs | Queue a job that starts when a GPU share is free |
| | Fine-tune a model | Train a model on your data in a booked time |
| | Ask for GPU time | Ask for more GPU hours |
| AI tools | Chat, Playground, Available models, Access keys | |
| Account and help | My notifications, Add-ons, What's built | |

Researchers and admins also see the researcher-tier models in **Chat** and **Available models**. The **Tier** column on Available models says whether a model is a Student or a Researcher model, and the Chat model picker labels each model the same way. Chat still starts on the student model; an answer from a researcher model counts against your token budget on the researcher tier. Students and faculty see only the student models.

## Old names

Addresses did not change, so bookmarks still work. Only the names in the menu did. Since rc.3 the page headings use the menu names too: Labs is **Build and publish labs**, Grading is **Grade work**, Monitoring and alerts is **GPU overview**, GPU allocation is **GPU bookings**, Waiting training jobs is **Training queue**, Model gateway is **Class model limits**, Model catalogue is **Models people can use**, My experiments is **Training jobs**, Request GPU hours is **Ask for GPU time**, Notebooks is **My notebooks**, Platform settings is **Limits**, Notification templates is **Notification messages**, Notification log is **Sent notifications**, Models is **Available models** and Endorse GPU hours is **GPU time requests**.

| Old name | New name |
| --- | --- |
| Waiting training jobs | Training queue, under Bookings and queue |
| GPU allocation | GPU bookings, under Bookings and queue |
| GPU monitoring | GPU overview |
| Model catalogue | Models people can use, under Manage models |
| Model gateway | Class model limits, under Manage models |
| Models (AI) | Available models |
| Settings, Features, Sign-in, Connections | Tabs of Studio settings |
| Notification templates, Notification log | Messages and Sent, under Notifications |
| Requests | Requests to approve |
| Role permissions | Roles and permissions |
| Grading | Grade work |
| Labs (Teaching) | Build and publish labs |
| Grades | My grades |
| Research home | Book a GPU |
| My experiments | Training jobs |
| Fine-tune | Fine-tune a model |
| Request GPU hours | Ask for GPU time |
| Endorse GPU hours | GPU time requests |
| Notifications (Account) | My notifications |
