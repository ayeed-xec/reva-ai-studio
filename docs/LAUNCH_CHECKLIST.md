# Launch checklist

What must be true before the first class of 60 students uses the studio. Tick an item only after trying it on the real server, not on a laptop.

## Must be done before the first class

| Done | Item | Who | How to check |
| --- | --- | --- | --- |
| [ ] | Real class model connected | IT | Settings, Connections, Check all shows "Connected". A student chat gets a sensible answer |
| [ ] | Real grader connected | IT and faculty | Submit one correct and one wrong notebook. The marks differ as expected |
| [ ] | Every lab to be taught has been run on the real server | Faculty | Run all, submit, and compare with the lab's solution |
| [ ] | Nightly backup runs, and one restore has been tried | IT | Settings, Backups shows a success. The restore was made on a spare server |
| [ ] | Email works | IT | My notifications, Send me a test arrives |
| [ ] | University sign-in works, or passwords are handed out | IT | One student and one teacher sign in on their own devices |
| [ ] | An emergency administrator exists | Admin | That person can sign in with a password when university sign-in is down |
| [ ] | Help contact is filled in | Admin | Settings, General. It then shows on the Help page |
| [ ] | The class list is imported and teachers are assigned | Admin | The batch shows the right number of students |
| [ ] | The semester is booked | Faculty | Timetable and booking, Semester. Cancel one test booking to confirm that it works |
| [ ] | A trial class of 5 to 10 students finishes one lab in two hours | Faculty | Watch where they stop, and fix that first |
| [ ] | A load check for 60 students at once | IT | See LOAD_TEST_REPORT.md and load-tests-on-cluster.md |

## Must be done before researchers use GPUs

| Done | Item | Who |
| --- | --- | --- |
| [ ] | A booked GPU session can be opened from the studio. Today the session starts, but no address is given | Development |
| [ ] | Decide whether booking a whole GPU card uses up a person's GPU time. No charge was found in the code | University, then development |
| [ ] | Failed training jobs show their log, not only an exit code | Development |
| [ ] | One real booking, one real training job and one real fine-tune are finished on the cluster | IT and one researcher |

## Decisions only the university can make

- [ ] Credits, attendance rule, passing mark and late submission rule for the 30-hour programme.
- [ ] Which 10 to 12 labs form the credited course. Publish only those to the batch: the marks file counts every published lab, and a lab not handed in counts as zero.
- [ ] Whether a student may submit again after marks are released. Today they may, and the new submission replaces the marked one in the marks view.
- [ ] How long student work and chats are kept, and who may read them.
- [ ] Whether the repository stays public. It contains internal documents such as IT_HANDOVER.md.
- [ ] The licence. Without a LICENSE file, others have no clear right to reuse the code, so it is public but not open source.
- [ ] Permission to use the REVA name and logo outside the university.

## Good to have soon after launch

- The notebook page for labs that are not story labs needs the new look.
- A student's finished steps are kept in the browser only. On another computer the code returns, but the step count starts at 0.
- A full check with a keyboard only, and with a screen reader.
