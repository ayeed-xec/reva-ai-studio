# Lab library: bundle format

The lab library holds ready-made labs that faculty preview and copy into their own labs.
Administrators add labs by uploading a **bundle**: one zip file holding many labs.

- Faculty guide: [LAB_LIBRARY_FACULTY.md](LAB_LIBRARY_FACULTY.md)
- Administrator guide: [LAB_LIBRARY_ADMIN.md](LAB_LIBRARY_ADMIN.md)

The repository holds no real labs. A tiny made-up bundle used by the tests lives in
`crates/plugins/studio-labs/tests/fixtures/sample-library/`. Copy its shape, not its content.

## Layout

```text
library.json
CV-01/
  manifest.json
  starter.ipynb
  solution.ipynb
  checks.py            optional
NLP-07/
  manifest.json        a planned lab has a manifest only
```

- `library.json` sits at the top of the zip. The zip may wrap everything in one folder
  (for example `my-library/library.json`); that is what most zip tools make, and it is accepted.
- Each lab has one folder, named exactly as its manifest `id`.
- A lab folder holds only the four files above, with no sub-folders.
- `__MACOSX/` folders and hidden files (names starting with `.`) are skipped.

### library.json

```json
{
  "format": 1,
  "title": "Department lab library, odd semester",
  "labs": ["CV-01", "NLP-07"]
}
```

| Field    | Required | Meaning                                                      |
|----------|----------|--------------------------------------------------------------|
| `format` | yes      | Always `1`.                                                  |
| `title`  | no       | A note for whoever reads the zip. It is not shown in Studio. |
| `labs`   | yes      | Every lab folder in the bundle, each listed once.            |

A lab folder that is not listed, or a listed lab with no folder, is refused, so a missing
folder never goes unnoticed.

## manifest.json

```json
{
  "id": "CV-01",
  "title": "Sorting tiny shapes",
  "version": 1,
  "status": "ready",
  "track": "CPU",
  "domain": "Computer vision",
  "modality": "Images",
  "year": 2,
  "level": "Beginner",
  "time": "90 minutes",
  "courses": ["CSE2001"],
  "course_mapping": "Unit 2: classifying with nearest neighbours",
  "program": "B.Tech CSE",
  "dataset": {
    "name": "Tiny shapes",
    "source_url": "https://example.org/tiny-shapes",
    "licence": "CC0-1.0",
    "library_slug": "tiny-shapes"
  },
  "objective": "Sort small drawings of shapes into circles and squares.",
  "steps": ["Load the shapes.", "Fit a nearest-neighbour model.", "Print the accuracy."],
  "expected_output": "An accuracy above 0.9 printed on the last line.",
  "assessment": [
    { "criterion": "The model trains", "points": 4 },
    { "criterion": "The accuracy is reported", "points": 6 }
  ]
}
```

| Field             | Ready lab | Planned lab | Rules                                                                 |
|-------------------|-----------|-------------|-----------------------------------------------------------------------|
| `id`              | required  | required    | 1–40 letters, digits, `-` or `_`, starting with a letter or digit. Same as the folder name. |
| `title`           | required  | required    | Up to 120 characters.                                                 |
| `version`         | required  | required    | A whole number from 1. Raise it to add a change (see Versions).       |
| `status`          | `ready`   | `planned`   | A planned lab is listed so faculty can plan, but cannot be used yet.  |
| `track`           | required  | required    | `CPU` or `GPU`. Decides where the copied lab runs.                    |
| `domain`          | required  | required    | Free text, such as `Computer vision`. Used as a filter.               |
| `modality`        | required  | optional    | Free text, such as `Images` or `Text`.                                |
| `year`            | required  | required    | Year of study, 1 to 6. Used as a filter.                              |
| `level`           | required  | required    | Free text, such as `Beginner`. Used as a filter.                      |
| `time`            | required  | optional    | How long the lab takes, such as `90 minutes`.                         |
| `courses`         | required  | required    | At least one course code. Used as a filter.                           |
| `course_mapping`  | optional  | optional    | How the lab maps onto the course, as text.                            |
| `program`         | optional  | optional    | The programme, such as `B.Tech CSE`.                                  |
| `dataset`         | optional  | optional    | See below.                                                            |
| `objective`       | required  | optional    | What students achieve. Becomes the copied lab's summary.              |
| `steps`           | required  | optional    | The steps students follow, in order.                                  |
| `expected_output` | required  | optional    | What a correct run shows.                                             |
| `assessment`      | required  | optional    | Criteria whose `points` add up to exactly **10**.                     |

Unknown fields are refused, so a misspelt field name is caught instead of silently ignored.

### dataset

| Field          | Meaning                                                          |
|----------------|------------------------------------------------------------------|
| `name`         | The dataset's name.                                              |
| `source_url`   | Where it comes from, starting with `https://` or `http://`.      |
| `licence`      | Its licence, such as `CC0-1.0`.                                  |
| `library_slug` | The Dataset library slug: lowercase letters, digits and hyphens. |

Datasets are mounted read-only at `~/datasets/<library_slug>/`, so notebooks should read from
that path. The slug is plain text: the upload does not check that the dataset exists, so ask
the dataset administrator to add it before faculty publish the lab.

## Notebooks and checks

| File             | Who gets it                    | Rules                                                     |
|------------------|--------------------------------|-----------------------------------------------------------|
| `starter.ipynb`  | Students (as `notebook.ipynb`) | Required for a ready lab. A Jupyter notebook, nbformat 4. |
| `solution.ipynb` | Faculty only                   | Required for a ready lab. A Jupyter notebook, nbformat 4. |
| `checks.py`      | Faculty and grading only       | Optional. Hidden grading checks in the grading format.    |

`checks.py` uses the grading plugin's format: one function per check, named `check_…`, with
its marks as the `points` default, failing with an `assert`.

```python
def check_model_trains(points=4):
    assert accuracy is not None, "Train the model before measuring it."
```

Students never receive `solution.ipynb` or `checks.py`. The student lab page, the student
file downloads and the in-browser notebook all leave them out.

## Limits

- Upload size: 100 MiB.
- Up to 5000 files, each up to 25 MiB once unzipped, 512 MiB in all.
- Files stored plainly or with deflate, which every common zip tool uses. Encrypted zips are refused.

## Validation

An upload is all or nothing. If any lab has a problem, **nothing** is added and the screen lists
every problem next to the lab it belongs to, for example:

| Lab    | Problem                                                                                      |
|--------|----------------------------------------------------------------------------------------------|
| CV-01  | The assessment in manifest.json awards 7 marks; it must add up to 10.                        |
| NLP-07 | A planned lab has a manifest only. Remove its notebooks and checks, or set status to ready.  |
| —      | library.json lists CV-02, but the bundle has no CV-02 folder.                                |

Fix them all, zip again and upload again.

## Versions

Every lab version is kept. When a bundle is uploaded again:

| The bundle has…                              | Result                                   |
|----------------------------------------------|------------------------------------------|
| the same version with the same files         | Reported as unchanged. Nothing is added. |
| a higher version                             | Added as a new version.                  |
| the same version with different files        | Refused: raise the version.              |
| a lower version than the library already has | Refused.                                 |

So an administrator can always re-upload the whole library: only labs whose version went up
are added.

A faculty lab copied from version 1 stays on version 1. When version 2 arrives, its lab page
says **A newer library version is available** with a **Compare** link. Nothing is ever
overwritten automatically; faculty copy the new version when they choose.

Faculty and administrators can also edit a library lab in the studio, or restore an older
version. Each edit or restore is saved as the next version, records who made it, and appears
in the lab's **History** with the upload, hide and show events. A later bundle for that lab
must have a version above the newest one, including edited versions.

## Making the zip

From the folder that holds `library.json`:

```bash
zip -r ../library.zip library.json */ -x '*/.ipynb_checkpoints/*'
```

On Windows, select `library.json` and the lab folders, then **Send to → Compressed (zipped) folder**.
On macOS, select them and choose **Compress**.

## Where things are stored

| What                 | Where                                                                    |
|----------------------|--------------------------------------------------------------------------|
| Labs and versions    | Tables `labs_library_labs` and `labs_library_versions`.                  |
| Uploads              | Table `labs_library_uploads`, plus an `audit_events` row per upload request. |
| Files                | The labs blob store, under `library/<id>/v<version>/`.                   |
| Copy source of a lab | `labs_labs.library_id` and `labs_labs.library_version`.                  |

## Permissions

| Permission            | Who has it by default | Allows                                          |
|-----------------------|-----------------------|-------------------------------------------------|
| `labs.browse_library` | Faculty, Admin        | Browse, preview, compare and copy library labs. |
| `labs.manage_library` | Admin                 | Upload bundles, see upload history, hide labs.  |
| `labs.edit_library`   | Faculty, Admin        | Edit library labs as new versions and restore old ones. |

Copying also needs `labs.create`, the same right needed to create a lab from scratch.

## Story labs

A browser lab can be told as a story instead of opening in JupyterLite. It is still an ordinary
notebook: the same four files, versions, submission and checks. Add a `reva_story` object to the
notebook's metadata and Studio shows the story page; without it the lab opens as a notebook.

| Notebook metadata `reva_story` | Meaning |
| --- | --- |
| `format` | Always `1`. |
| `title`, `tagline`, `minutes`, `skills` | What the cover shows. |
| `packages` | Python packages to load before the first cell, such as `pandas`. They must be in the installed Pyodide build. |
| `brief`, `outcome` | The problem, in Markdown, and what the student hands in. Shown on the overview page, so the notebook itself stays short. |
| `cover` | `image` (a data URI), `alt` and `caption`. Draw it from the lab's own data. |
| `files` | The data panel beside the notebook: `name`, `about`, `rows`, `unit`, `licence`, `source`, `source_url` and `columns` (`name`, `about`, `range`, and optional `bars` for a small chart). |
| `marks` | The marking scheme: `criterion` and `points`. |
| `compute` | `gpu` opens the graphics card of the student's own computer through WebGPU. The lab must still work without one. Leave it out for a CPU lab. |
| `chapters` | In order, each with `id`, `title` and `summary`. |

Each cell's metadata may hold a `reva_story` object with its `chapter` and a `kind`:

| `kind` | Cell | Extra fields |
| --- | --- | --- |
| `text` | Markdown | None. |
| `code` | Code the student runs and may change | `title` |
| `setup` | Code that runs first and is not shown | None. |
| `task` | Code the student completes; blanks are written `____` | `title`, `check`, `success`, `hints` |
| `question` | Markdown | `prompt`, `options` (each `text`, `reply`, `right`) |
| `explore` | Markdown | `function`, `title`, `unit`, `controls`; calls the student's function, which returns one number per bar: 24 hours, or one for each of the optional `labels` |

A task's `check` is Python that raises `AssertionError` with a helpful message. It is practice
feedback and students can read it in the notebook file, so marks still come only from `checks.py`.
Running a cell first runs any earlier code that has not run yet. Students can add their own cells;
they are saved and submitted with the rest.

In a `gpu` lab, `reva_graphics.similarity(left, right, rows, columns, length)` multiplies every row
of one table with every row of another on the student's graphics card. It exists only in the story
page, and `reva_graphics.ready()` is false when the computer has no usable card, so the lab's setup
cell must fall back to NumPy. Grading always uses the fallback. Give such a lab the track `CPU` in
`manifest.json`: the track `GPU` reserves the university's shared GPU and needs a class session.
