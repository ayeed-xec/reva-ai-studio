use std::collections::BTreeMap;

use serde_json::Value;

const MAX_LINE_BYTES: usize = 64 * 1_024;
const MAX_PART_BYTES: usize = 96 * 1_024;
const PART_VARIABLE: &str = "REVA_DATASET_PART_";
const BYTES_PER_KIB: usize = 1_024;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum DatasetRefusal {
    #[error(
        "The file is {kib} KB; class datasets may be up to {limit_kib} KB. Use fewer or shorter examples."
    )]
    TooLarge { kib: usize, limit_kib: usize },
    #[error(
        "The file has no examples. Put one example on each line as a JSON object with a text field, such as {{\"text\": \"Question: ... Answer: ...\"}}."
    )]
    Empty,
    #[error(
        "Line {line} is longer than 64 KB. Split long examples so that each line stays under 64 KB."
    )]
    LongLine { line: usize },
    #[error(
        "Line {line} is not a JSON object with a text field. Each line must look like {{\"text\": \"Question: ... Answer: ...\"}}."
    )]
    NotAnExample { line: usize },
}

pub(crate) fn examples_in(content: &str, max_bytes: usize) -> Result<u32, DatasetRefusal> {
    if content.len() > max_bytes {
        return Err(DatasetRefusal::TooLarge {
            kib: content.len().div_ceil(BYTES_PER_KIB),
            limit_kib: max_bytes / BYTES_PER_KIB,
        });
    }
    let mut examples: u32 = 0;
    for (index, line) in content.lines().enumerate() {
        let number = index.saturating_add(1);
        if line.trim().is_empty() {
            continue;
        }
        if line.len() > MAX_LINE_BYTES {
            return Err(DatasetRefusal::LongLine { line: number });
        }
        let is_example = serde_json::from_str::<Value>(line)
            .ok()
            .is_some_and(|value| value.get("text").is_some_and(Value::is_string));
        if !is_example {
            return Err(DatasetRefusal::NotAnExample { line: number });
        }
        examples = examples.saturating_add(1);
    }
    if examples == 0 {
        return Err(DatasetRefusal::Empty);
    }
    Ok(examples)
}

pub(crate) fn as_environment(content: &str) -> BTreeMap<String, String> {
    let mut parts: Vec<String> = Vec::new();
    for line in content.lines().filter(|line| !line.trim().is_empty()) {
        match parts.last_mut() {
            Some(part) if part.len() + line.len() < MAX_PART_BYTES => {
                part.push_str(line);
                part.push('\n');
            }
            _ => parts.push(format!("{line}\n")),
        }
    }
    parts
        .into_iter()
        .enumerate()
        .map(|(index, part)| (format!("{PART_VARIABLE}{index:03}"), part))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{DatasetRefusal, as_environment, examples_in};

    const LIMIT: usize = 256 * 1_024;

    #[test]
    fn counts_one_example_per_line_and_skips_blank_lines() {
        let content =
            "{\"text\": \"Q: 2+2? A: 4\"}\n\n{\"text\": \"Q: capital of India? A: New Delhi\"}\n";

        assert_eq!(examples_in(content, LIMIT), Ok(2));
    }

    #[test]
    fn names_the_first_line_that_is_not_an_example() {
        let content = "{\"text\": \"fine\"}\n{\"prompt\": \"no text field\"}\n";

        assert_eq!(
            examples_in(content, LIMIT),
            Err(DatasetRefusal::NotAnExample { line: 2 })
        );
    }

    #[test]
    fn refuses_a_file_over_the_size_limit_and_an_empty_one() {
        let big = "{\"text\": \"x\"}\n".repeat(30_000);

        assert_eq!(
            examples_in(&big, LIMIT),
            Err(DatasetRefusal::TooLarge {
                kib: 411,
                limit_kib: 256
            })
        );
        assert_eq!(examples_in("\n \n", LIMIT), Err(DatasetRefusal::Empty));
    }

    #[test]
    fn splits_the_dataset_into_whole_lines_that_each_fit_an_environment_variable() {
        let line = format!("{{\"text\": \"{}\"}}", "a".repeat(40_000));
        let content = [line.as_str(); 5].join("\n");

        let parts = as_environment(&content);

        assert_eq!(
            parts.keys().collect::<Vec<_>>(),
            [
                "REVA_DATASET_PART_000",
                "REVA_DATASET_PART_001",
                "REVA_DATASET_PART_002"
            ]
        );
        assert_eq!(
            parts.values().map(String::as_str).collect::<String>(),
            format!("{content}\n")
        );
        assert!(parts.values().all(|part| part.len() < 96 * 1_024));
    }
}
