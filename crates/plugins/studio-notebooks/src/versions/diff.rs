use serde::Serialize;

use super::view::{Cell, CellKind};

const MOST_COMPARISONS: usize = 4_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Change {
    Same,
    Changed,
    Added,
    Removed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LineChange {
    Same,
    Added,
    Removed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Line {
    pub change: LineChange,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct CellChange {
    pub change: Change,
    pub kind: CellKind,
    pub before: Option<u32>,
    pub after: Option<u32>,
    pub source: Vec<Line>,
    pub outputs: Vec<Line>,
}

fn position(index: usize) -> u32 {
    u32::try_from(index + 1).unwrap_or(u32::MAX)
}

fn common<T>(before: &[T], after: &[T], same: impl Fn(&T, &T) -> bool) -> Vec<(usize, usize)> {
    let width = after.len() + 1;
    if (before.len() + 1).saturating_mul(width) > MOST_COMPARISONS {
        let prefix = before
            .iter()
            .zip(after)
            .take_while(|(left, right)| same(left, right))
            .count();
        return (0..prefix).map(|index| (index, index)).collect();
    }
    let mut longest = vec![0_u32; (before.len() + 1) * width];
    for i in (0..before.len()).rev() {
        for j in (0..after.len()).rev() {
            longest[i * width + j] = if same(&before[i], &after[j]) {
                longest[(i + 1) * width + j + 1] + 1
            } else {
                longest[(i + 1) * width + j].max(longest[i * width + j + 1])
            };
        }
    }
    let mut pairs = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < before.len() && j < after.len() {
        if same(&before[i], &after[j]) {
            pairs.push((i, j));
            i += 1;
            j += 1;
        } else if longest[(i + 1) * width + j] >= longest[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pairs
}

fn all(text: &str, change: LineChange) -> Vec<Line> {
    text.lines()
        .map(|line| Line {
            change,
            text: line.to_owned(),
        })
        .collect()
}

pub(crate) fn lines(before: &str, after: &str) -> Vec<Line> {
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = after.lines().collect();
    let mut result = Vec::new();
    let (mut i, mut j) = (0, 0);
    for (matched_old, matched_new) in common(&old, &new, |left, right| left == right)
        .into_iter()
        .chain([(old.len(), new.len())])
    {
        result.extend(old[i..matched_old].iter().map(|text| Line {
            change: LineChange::Removed,
            text: (*text).to_owned(),
        }));
        result.extend(new[j..matched_new].iter().map(|text| Line {
            change: LineChange::Added,
            text: (*text).to_owned(),
        }));
        if let Some(text) = old.get(matched_old) {
            result.push(Line {
                change: LineChange::Same,
                text: (*text).to_owned(),
            });
        }
        i = matched_old + 1;
        j = matched_new + 1;
    }
    result
}

fn compared(before: (usize, &Cell), after: (usize, &Cell)) -> CellChange {
    let source = lines(&before.1.source, &after.1.source);
    let outputs = lines(&before.1.output_text(), &after.1.output_text());
    let same = before.1.kind == after.1.kind
        && source
            .iter()
            .chain(&outputs)
            .all(|line| line.change == LineChange::Same);
    CellChange {
        change: if same { Change::Same } else { Change::Changed },
        kind: after.1.kind,
        before: Some(position(before.0)),
        after: Some(position(after.0)),
        source,
        outputs,
    }
}

fn alone(index: usize, cell: &Cell, change: Change) -> CellChange {
    let (line, before, after) = if change == Change::Added {
        (LineChange::Added, None, Some(position(index)))
    } else {
        (LineChange::Removed, Some(position(index)), None)
    };
    CellChange {
        change,
        kind: cell.kind,
        before,
        after,
        source: all(&cell.source, line),
        outputs: all(&cell.output_text(), line),
    }
}

pub(crate) fn compare(before: &[Cell], after: &[Cell]) -> Vec<CellChange> {
    let matched = common(before, after, |left, right| {
        left.kind == right.kind && left.source == right.source
    });
    let mut changes = Vec::new();
    let (mut i, mut j) = (0, 0);
    for (matched_before, matched_after) in matched.into_iter().chain([(before.len(), after.len())])
    {
        let removed = &before[i..matched_before];
        let added = &after[j..matched_after];
        let paired = removed.len().min(added.len());
        for offset in 0..paired {
            changes.push(compared(
                (i + offset, &removed[offset]),
                (j + offset, &added[offset]),
            ));
        }
        for (offset, cell) in removed.iter().enumerate().skip(paired) {
            changes.push(alone(i + offset, cell, Change::Removed));
        }
        for (offset, cell) in added.iter().enumerate().skip(paired) {
            changes.push(alone(j + offset, cell, Change::Added));
        }
        if let (Some(old), Some(new)) = (before.get(matched_before), after.get(matched_after)) {
            changes.push(compared((matched_before, old), (matched_after, new)));
        }
        i = matched_before + 1;
        j = matched_after + 1;
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::{Change, LineChange, compare, lines};
    use crate::versions::view::{Cell, CellKind, Output, OutputKind};

    fn code(source: &str, printed: &str) -> Cell {
        Cell {
            kind: CellKind::Code,
            source: source.to_owned(),
            execution_count: None,
            outputs: vec![Output {
                kind: OutputKind::Text,
                text: printed.to_owned(),
                media_type: None,
                data: None,
            }],
        }
    }

    #[test]
    fn marks_changed_lines_inside_a_cell() {
        let changes: Vec<(LineChange, String)> =
            lines("a = 1\nb = 2\nprint(a)", "a = 1\nb = 3\nprint(a)")
                .into_iter()
                .map(|line| (line.change, line.text))
                .collect();
        assert_eq!(
            changes,
            vec![
                (LineChange::Same, "a = 1".to_owned()),
                (LineChange::Removed, "b = 2".to_owned()),
                (LineChange::Added, "b = 3".to_owned()),
                (LineChange::Same, "print(a)".to_owned()),
            ]
        );
    }

    #[test]
    fn lines_up_cells_and_reports_added_removed_and_changed_ones() {
        let before = [
            code("import numpy", ""),
            code("x = 1", "1"),
            code("old()", ""),
        ];
        let after = [
            code("import numpy", ""),
            code("new()", ""),
            code("x = 1", "2"),
        ];
        let changes: Vec<(Change, Option<u32>, Option<u32>)> = compare(&before, &after)
            .into_iter()
            .map(|cell| (cell.change, cell.before, cell.after))
            .collect();
        assert_eq!(
            changes,
            vec![
                (Change::Same, Some(1), Some(1)),
                (Change::Added, None, Some(2)),
                (Change::Changed, Some(2), Some(3)),
                (Change::Removed, Some(3), None),
            ]
        );
    }

    #[test]
    fn pairs_edited_cells_in_place() {
        let changes = compare(&[code("x = 1", "")], &[code("x = 2", "")]);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].change, Change::Changed);
        assert_eq!(changes[0].source.len(), 2);
    }
}
