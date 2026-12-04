# Lab library: guide for administrators

You keep the lab library stocked. You upload bundles of ready-made labs; faculty then find
them under **Teaching → Lab library** and copy them into their own labs. The bundle format is
in [LAB_LIBRARY.md](LAB_LIBRARY.md).

## Upload a bundle

1. Open **Administration → Lab library**.
2. Under **Upload a bundle**, choose the **Bundle file (.zip)** and choose **Upload bundle**.
3. Read the result:
   - **Added** lists each lab and version that is new in the library.
   - **Already in the library** lists labs whose version and files were already there.

Uploading is all or nothing. If anything in the bundle is wrong, **nothing is added** and the
page lists every problem next to its lab, or under **Whole bundle** for problems with
`library.json` or the zip itself. Fix them all, zip again and upload again.

Every upload is recorded twice: in **Upload history** on the same page (who, when, file name,
how many labs were added or unchanged) and in the audit log.

## Publish a change to a lab

1. Edit the lab's files and raise its `version` in `manifest.json`, for example from 1 to 2.
2. Upload the bundle again. You can upload the whole library each time: labs whose version
   did not change are reported as already in the library.

Faculty who copied an older version see **A newer library version is available** on their lab,
with a **Compare** link. Their labs are never changed for them.

The library refuses a bundle that has:

- the same version of a lab with different files. Raise the version.
- a lower version than the library already has. Use the newest version number.

## Hide a lab

In **Labs in the library**, choose **Hide** next to a lab to take it out of the faculty library,
for example while you fix it. Faculty can no longer see or copy it. Labs they already copied
keep working, and their students are not affected.

Choose **Show** to put it back. Hidden labs stay visible to administrators, marked
**Hidden from faculty**.

## Planned labs

Give a lab `"status": "planned"` and a manifest only, to tell faculty it is coming. They can read
and filter it but not use it. When it is ready, add its notebooks, set `"status": "ready"`,
raise its `version` and upload again.

## Datasets

A lab's `dataset.library_slug` names a folder in the Dataset library, mounted read-only at
`~/datasets/<slug>/`. The upload does not check that the dataset exists. Add the dataset before
faculty publish the lab, or students' notebooks will not find their data.

## Who can do what

| Permission            | Default roles  | Allows                                          |
|-----------------------|----------------|-------------------------------------------------|
| `labs.browse_library` | Faculty, Admin | Browse, preview, compare and copy library labs. |
| `labs.manage_library` | Admin          | Upload bundles, see upload history, hide labs.  |
| `labs.edit_library`   | Faculty, Admin | Edit library labs as new versions and restore old ones. |

Change these under **People and classes → Roles and permissions** like any other permission. Copying a lab also
needs `labs.create`.

## Keep solutions private

- Never put a solution in `starter.ipynb`: that notebook goes to students as it is.
- `solution.ipynb` and `checks.py` are never sent to students, by any page, download or
  notebook. Keep bundles that hold them out of shared drives and public repositories.

## Server limits

The upload limit is 100 MiB. The reference nginx site
(`deploy/rivo/nginx/reva-studio.conf`) allows 100 MiB on `/api/labs/library/bundles`. If you run
another proxy in front of Studio, raise its body limit for that path too; otherwise uploads fail
with "413 Request Entity Too Large" before they reach Studio.
