use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::library::manifest::{LibraryManifest, Status, is_library_id};
use crate::library::notebook;
use crate::library::zip::Entry;

pub const INDEX: &str = "library.json";
pub const MANIFEST: &str = "manifest.json";
pub const STARTER: &str = "starter.ipynb";
pub const SOLUTION: &str = "solution.ipynb";
pub const CHECKS: &str = "checks.py";
const FORMAT: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub lab: Option<String>,
    pub message: String,
}

impl Problem {
    pub fn bundle(message: impl Into<String>) -> Self {
        Self {
            lab: None,
            message: message.into(),
        }
    }

    pub fn lab(lab: &str, message: impl Into<String>) -> Self {
        Self {
            lab: Some(lab.to_owned()),
            message: message.into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct BundleLab {
    pub manifest: LibraryManifest,
    pub manifest_bytes: Vec<u8>,
    pub starter: Option<Vec<u8>>,
    pub solution: Option<Vec<u8>>,
    pub checks: Option<Vec<u8>>,
}

pub fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

impl BundleLab {
    pub fn content_sha256(&self) -> Result<String, serde_json::Error> {
        let mut digest = Sha256::new();
        let manifest = serde_json::to_vec(&self.manifest)?;
        for (name, bytes) in [
            (MANIFEST, Some(&manifest)),
            (STARTER, self.starter.as_ref()),
            (SOLUTION, self.solution.as_ref()),
            (CHECKS, self.checks.as_ref()),
        ] {
            if let Some(bytes) = bytes {
                digest.update(name.as_bytes());
                digest.update(u64::try_from(bytes.len()).unwrap_or(u64::MAX).to_le_bytes());
                digest.update(bytes);
            }
        }
        Ok(hex::encode(digest.finalize()))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    format: u32,
    #[serde(default, rename = "title")]
    _title: String,
    labs: Vec<String>,
}

fn without_wrapping_folder(entries: Vec<Entry>) -> Vec<Entry> {
    if entries.iter().any(|entry| entry.path == INDEX) {
        return entries;
    }
    let suffix = format!("/{INDEX}");
    let Some(root) = entries
        .iter()
        .find_map(|entry| entry.path.strip_suffix(&suffix))
        .filter(|root| !root.contains('/'))
        .map(|root| format!("{root}/"))
    else {
        return entries;
    };
    if !entries.iter().all(|entry| entry.path.starts_with(&root)) {
        return entries;
    }
    entries
        .into_iter()
        .map(|entry| Entry {
            path: entry
                .path
                .strip_prefix(&root)
                .unwrap_or(&entry.path)
                .to_owned(),
            bytes: entry.bytes,
        })
        .collect()
}

fn read_index(bytes: Option<&Vec<u8>>, problems: &mut Vec<Problem>) -> Option<Vec<String>> {
    let Some(bytes) = bytes else {
        problems.push(Problem::bundle(
            "The bundle has no library.json at its top. Add library.json next to the lab folders.",
        ));
        return None;
    };
    match serde_json::from_slice::<Index>(bytes) {
        Err(error) => {
            problems.push(Problem::bundle(format!(
                "library.json could not be read: {error}."
            )));
            None
        }
        Ok(index) if index.format != FORMAT => {
            problems.push(Problem::bundle(format!(
                "library.json says format {}; this studio reads format {FORMAT}.",
                index.format
            )));
            None
        }
        Ok(index) => Some(index.labs),
    }
}

fn read_checks(lab: &str, bytes: &[u8], problems: &mut Vec<Problem>) {
    match std::str::from_utf8(bytes) {
        Err(_) => problems.push(Problem::lab(
            lab,
            "checks.py is not plain text. Save it as UTF-8 Python.",
        )),
        Ok(text) if !text.lines().any(|line| line.starts_with("def check_")) => {
            problems.push(Problem::lab(
                lab,
                "checks.py has no check_ function. Write each hidden check as def check_name(points=N): with an assert, as grading expects.",
            ));
        }
        Ok(_) => {}
    }
}

fn read_notebooks(
    folder: &str,
    notebooks: [(&str, Option<&Vec<u8>>); 2],
    problems: &mut Vec<Problem>,
) {
    for (name, notebook) in notebooks {
        match notebook {
            None => problems.push(Problem::lab(
                folder,
                format!("A ready lab needs {name}. Add it, or set status to planned."),
            )),
            Some(bytes) => {
                if let Err(problem) = notebook::read(bytes) {
                    problems.push(Problem::lab(folder, format!("{name} {problem}.")));
                }
            }
        }
    }
}

pub(crate) fn read_lab(
    folder: &str,
    mut files: BTreeMap<String, Vec<u8>>,
    problems: &mut Vec<Problem>,
) -> Option<BundleLab> {
    let before = problems.len();
    let Some(manifest_bytes) = files.remove(MANIFEST) else {
        problems.push(Problem::lab(
            folder,
            "The lab folder has no manifest.json. Every lab needs one.",
        ));
        return None;
    };
    let manifest: LibraryManifest = match serde_json::from_slice(&manifest_bytes) {
        Ok(manifest) => manifest,
        Err(error) => {
            problems.push(Problem::lab(
                folder,
                format!("manifest.json could not be read: {error}."),
            ));
            return None;
        }
    };
    if manifest.id != folder {
        problems.push(Problem::lab(
            folder,
            format!(
                "manifest.json says the id is {}, but its folder is {folder}. Name the folder after the id.",
                manifest.id
            ),
        ));
    }
    problems.extend(
        manifest
            .problems()
            .into_iter()
            .map(|message| Problem::lab(folder, message)),
    );
    let starter = files.remove(STARTER);
    let solution = files.remove(SOLUTION);
    let checks = files.remove(CHECKS);
    for name in files.keys() {
        problems.push(Problem::lab(
            folder,
            format!(
                "{name} is not a lab library file. A lab folder holds manifest.json, starter.ipynb, solution.ipynb and optionally checks.py; remove {name}."
            ),
        ));
    }
    match manifest.status {
        Status::Planned => {
            if starter.is_some() || solution.is_some() || checks.is_some() {
                problems.push(Problem::lab(
                    folder,
                    "A planned lab has a manifest only. Remove its notebooks and checks, or set status to ready.",
                ));
            }
        }
        Status::Ready => {
            read_notebooks(
                folder,
                [(STARTER, starter.as_ref()), (SOLUTION, solution.as_ref())],
                problems,
            );
            if let Some(bytes) = &checks {
                read_checks(folder, bytes, problems);
            }
        }
    }
    (problems.len() == before).then_some(BundleLab {
        manifest,
        manifest_bytes,
        starter,
        solution,
        checks,
    })
}

fn compare_index(
    listed: &[String],
    folders: &BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    problems: &mut Vec<Problem>,
) {
    let mut seen = BTreeSet::new();
    for id in listed {
        if !seen.insert(id.as_str()) {
            problems.push(Problem::lab(id, "library.json lists this lab twice."));
        } else if !folders.contains_key(id) {
            problems.push(Problem::lab(
                id,
                format!("library.json lists {id}, but the bundle has no {id} folder."),
            ));
        }
    }
    for folder in folders.keys() {
        if !seen.contains(folder.as_str()) {
            problems.push(Problem::lab(
                folder,
                format!(
                    "The {folder} folder is not listed in library.json. Add it to labs, or remove the folder."
                ),
            ));
        }
    }
}

pub fn parse(entries: Vec<Entry>) -> Result<Vec<BundleLab>, Vec<Problem>> {
    let mut problems = Vec::new();
    let mut index = None;
    let mut folders: BTreeMap<String, BTreeMap<String, Vec<u8>>> = BTreeMap::new();
    for entry in without_wrapping_folder(entries) {
        if entry.path == INDEX {
            index = Some(entry.bytes);
            continue;
        }
        match entry.path.split('/').collect::<Vec<_>>().as_slice() {
            [folder, name] => {
                folders
                    .entry((*folder).to_owned())
                    .or_default()
                    .insert((*name).to_owned(), entry.bytes);
            }
            [name] => problems.push(Problem::bundle(format!(
                "{name} is outside a lab folder. Put each lab's files in a folder named after its id."
            ))),
            [folder, ..] => problems.push(Problem::lab(
                folder,
                format!(
                    "{} is in a sub-folder. Keep a lab's files directly in its folder.",
                    entry.path
                ),
            )),
            [] => {}
        }
    }
    if let Some(listed) = read_index(index.as_ref(), &mut problems) {
        compare_index(&listed, &folders, &mut problems);
    }
    let mut labs = Vec::new();
    for (folder, files) in folders {
        if !is_library_id(&folder) {
            problems.push(Problem::lab(
                &folder,
                "A lab folder name must be 1 to 40 letters, digits, '-' or '_', starting with a letter or digit, such as CV-01.",
            ));
            continue;
        }
        if let Some(lab) = read_lab(&folder, files, &mut problems) {
            labs.push(lab);
        }
    }
    if labs.is_empty() && problems.is_empty() {
        problems.push(Problem::bundle(
            "The bundle has no labs. Add one folder per lab next to library.json.",
        ));
    }
    if problems.is_empty() {
        Ok(labs)
    } else {
        Err(problems)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::json;

    use super::*;
    use crate::library::manifest::tests::ready_manifest;

    pub(crate) const NOTEBOOK: &[u8] = br##"{"nbformat": 4, "nbformat_minor": 5, "metadata": {}, "cells": [{"cell_type": "markdown", "metadata": {}, "source": "# Shapes"}]}"##;
    pub(crate) const CHECKS_PY: &[u8] =
        b"def check_accuracy(points=10):\n    assert accuracy > 0.9\n";

    fn entry(path: &str, bytes: &[u8]) -> Entry {
        Entry {
            path: path.to_owned(),
            bytes: bytes.to_vec(),
        }
    }

    fn index(labs: &[&str]) -> Entry {
        entry(
            INDEX,
            json!({"format": 1, "title": "Sample", "labs": labs})
                .to_string()
                .as_bytes(),
        )
    }

    fn ready_lab(id: &str) -> Vec<Entry> {
        vec![
            entry(
                &format!("{id}/{MANIFEST}"),
                ready_manifest(id, 1).to_string().as_bytes(),
            ),
            entry(&format!("{id}/{STARTER}"), NOTEBOOK),
            entry(&format!("{id}/{SOLUTION}"), NOTEBOOK),
            entry(&format!("{id}/{CHECKS}"), CHECKS_PY),
        ]
    }

    fn messages(problems: &[Problem]) -> Vec<(Option<&str>, &str)> {
        problems
            .iter()
            .map(|problem| (problem.lab.as_deref(), problem.message.as_str()))
            .collect()
    }

    #[test]
    fn a_wrapping_folder_from_compress_is_looked_through() -> Result<(), Vec<Problem>> {
        let entries: Vec<Entry> = std::iter::once(index(&["DEMO-01"]))
            .chain(ready_lab("DEMO-01"))
            .map(|entry| Entry {
                path: format!("hub/{}", entry.path),
                bytes: entry.bytes,
            })
            .collect();

        let ids: Vec<String> = parse(entries)?
            .into_iter()
            .map(|lab| lab.manifest.id)
            .collect();
        assert_eq!(ids, ["DEMO-01"]);
        Ok(())
    }

    #[test]
    fn every_bad_lab_gets_its_own_problem() {
        let mut entries = vec![index(&["DEMO-01", "DEMO-02", "DEMO-03"])];
        entries.extend(ready_lab("DEMO-01"));
        entries.push(entry(
            "DEMO-02/manifest.json",
            ready_manifest("DEMO-02", 1).to_string().as_bytes(),
        ));
        entries.push(entry("DEMO-02/starter.ipynb", NOTEBOOK));
        entries.push(entry("DEMO-02/notes.txt", b"x"));
        entries.push(entry("DEMO-04/manifest.json", b"{}"));

        let problems = parse(entries).err().unwrap_or_default();
        assert_eq!(
            messages(&problems),
            [
                (
                    Some("DEMO-03"),
                    "library.json lists DEMO-03, but the bundle has no DEMO-03 folder."
                ),
                (
                    Some("DEMO-04"),
                    "The DEMO-04 folder is not listed in library.json. Add it to labs, or remove the folder."
                ),
                (
                    Some("DEMO-02"),
                    "notes.txt is not a lab library file. A lab folder holds manifest.json, starter.ipynb, solution.ipynb and optionally checks.py; remove notes.txt."
                ),
                (
                    Some("DEMO-02"),
                    "A ready lab needs solution.ipynb. Add it, or set status to planned."
                ),
                (
                    Some("DEMO-04"),
                    "manifest.json could not be read: missing field `id` at line 1 column 2."
                ),
            ]
        );
    }

    #[test]
    fn a_planned_lab_is_a_manifest_only() {
        let mut manifest = ready_manifest("DEMO-09", 1);
        manifest["status"] = json!("planned");
        let entries = vec![
            index(&["DEMO-09"]),
            entry("DEMO-09/manifest.json", manifest.to_string().as_bytes()),
            entry("DEMO-09/starter.ipynb", NOTEBOOK),
        ];

        assert_eq!(
            messages(&parse(entries).err().unwrap_or_default()),
            [(
                Some("DEMO-09"),
                "A planned lab has a manifest only. Remove its notebooks and checks, or set status to ready."
            )]
        );
    }

    #[test]
    fn checks_follow_the_grading_format() {
        let mut entries = vec![index(&["DEMO-01"])];
        entries.extend(ready_lab("DEMO-01"));
        if let Some(checks) = entries.last_mut() {
            checks.bytes = b"assert accuracy > 0.9\n".to_vec();
        }

        assert_eq!(parse(entries).err().map(|problems| problems.len()), Some(1));
    }

    #[test]
    fn the_folder_is_named_after_the_id() {
        let mut entries = vec![index(&["DEMO-07"])];
        entries.extend(ready_lab("DEMO-01").into_iter().map(|entry| Entry {
            path: entry.path.replace("DEMO-01", "DEMO-07"),
            bytes: entry.bytes,
        }));

        assert_eq!(
            messages(&parse(entries).err().unwrap_or_default()),
            [(
                Some("DEMO-07"),
                "manifest.json says the id is DEMO-01, but its folder is DEMO-07. Name the folder after the id."
            )]
        );
    }

    #[test]
    fn a_bundle_without_library_json_is_refused() {
        assert_eq!(
            messages(&parse(ready_lab("DEMO-01")).err().unwrap_or_default()),
            [(
                None,
                "The bundle has no library.json at its top. Add library.json next to the lab folders."
            )]
        );
    }
}
