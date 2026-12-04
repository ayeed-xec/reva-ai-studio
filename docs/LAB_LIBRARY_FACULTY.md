# Lab library: guide for faculty

The lab library is a shelf of ready-made labs. You can look through it, read a lab before
you commit to it, and copy it into your own lab in one step. Your copy is yours: edit it,
add your team, and publish it to your batches as with any lab you made yourself.

## Find a lab

1. Open **Teaching → Lab library**.
2. Narrow the list with the filters: **course**, **year**, **track** (CPU or GPU), **domain**
   and **level**. Type in **Search** to match words in the lab code, title, objective, course,
   domain or programme.
3. Each lab shows its title, course, year, level, how long it takes and whether it is
   **Ready** or **Planned**.

A **Planned** lab is on its way. You can read what it will cover, to plan your semester,
but you cannot use it yet.

## Read a lab before using it

Open a lab to see:

- **What students do**: the objective, the steps and the expected output.
- **Assessment**: the marking scheme, out of 10.
- **Dataset**: its name, source and licence, and the folder it appears in for notebooks
  (`~/datasets/<name>/`).
- **Starter notebook**: exactly what students will see, read-only.
- **What comes with this lab**: whether a solution notebook and hidden grading checks are
  included.

The preview never shows the solution or the hidden checks. You get them when you copy the lab.

## Use this lab

1. On the lab's page, under **Use this lab**, check the **Lab code** (1 to 40 letters, digits or
   hyphens, such as `CV-01`) and the **Title**. Both start from the library's values; change
   them if you like, for example when you already have a lab with that code.
2. Choose **Use this lab**.
3. Studio creates a new lab owned by you, at version 1, and opens it.

Your new lab holds:

| File             | Who sees it                                             |
|------------------|---------------------------------------------------------|
| `notebook.ipynb` | Your students. It is the library's starter notebook.    |
| `solution.ipynb` | You, your lab team and administrators. Never students.  |
| `checks.py`      | You, your lab team and grading. Never students.         |

Publish it to a batch from the lab page as usual.

## When the library gets a newer version

Your lab remembers which library lab and version it came from. When the library gets a newer
version, your lab page says:

> **A newer library version is available** · **Compare**

**Compare** shows what changed, field by field, and whether the starter, solution or checks
changed. Your lab is never changed for you. To take the new version, open it in the library
and choose **Use this lab** again. That makes a new lab; your old lab and its published work
stay as they are.

## Edit a library lab

Faculty and administrators see **Edit** on the newest version of a library lab. Change the
details, or choose a new starter notebook, solution notebook or `checks.py` to replace one,
then **Save as a new version**. The lab gets the next version number; the version you started
from stays as it was, and labs already copied from the library do not change. If someone
saved a newer version while you were editing, the studio asks you to open it and edit again.

The **History** tab lists every upload, edit, restore, hide and show: who did it, their role,
when, which details changed, and which files were added, removed or changed. A changed starter
notebook shows the changed lines. Solutions and hidden checks are only named, never shown.
**Restore version N** saves that version again as the newest one; the restore is recorded too.

## Questions

| Question                                  | Answer                                                                           |
|-------------------------------------------|----------------------------------------------------------------------------------|
| A lab I used has gone from the library.   | An administrator hid it. Your copy keeps working.                                |
| I cannot use a lab.                       | It is planned, or your account cannot create labs. Ask an administrator.         |
| The notebook cannot find its dataset.     | Ask an administrator to add the dataset named on the lab page to the Dataset library. |
| Can I change my copy?                     | Yes. It is your lab: edit its files, manifest and team as usual.                 |
