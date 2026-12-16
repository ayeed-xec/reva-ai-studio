pub(crate) mod store;

use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::shelf::LabPlan;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Section {
    pub experiment: Uuid,
    pub heading: String,
    pub aim: String,
    pub instructions: String,
    pub gpu: bool,
}

pub(crate) fn sections_of(plan: &LabPlan) -> Vec<Section> {
    let mut planned = plan.experiments.clone();
    planned.sort_by_key(|section| section.position);
    planned
        .into_iter()
        .enumerate()
        .map(|(index, section)| Section {
            experiment: section.experiment,
            heading: format!("Experiment {}: {}", index + 1, section.title.trim()),
            aim: section.aim,
            instructions: section.instructions,
            gpu: section.gpu,
        })
        .collect()
}

fn lines(text: &str) -> Vec<String> {
    text.split_inclusive('\n').map(str::to_owned).collect()
}

pub(crate) fn skeleton(title: &str, sections: &[Section]) -> Value {
    let mut cells = vec![json!({
        "cell_type": "markdown",
        "metadata": {},
        "source": lines(&format!("# {title}\n\nWrite your own code under each experiment. CPU experiments run any time; GPU experiments run in your GPU turn.")),
    })];
    for section in sections {
        let device = if section.gpu { "GPU" } else { "CPU" };
        let mut text = format!("## {}\n\nRuns on: {device}", section.heading);
        let aim = section.aim.trim();
        if !aim.is_empty() {
            text.push_str("\n\nAim: ");
            text.push_str(aim);
        }
        cells.push(json!({
            "cell_type": "markdown",
            "metadata": { "studio": { "experiment": section.experiment } },
            "source": lines(&text),
        }));
        cells.push(json!({
            "cell_type": "code",
            "execution_count": null,
            "metadata": { "studio": { "experiment": section.experiment } },
            "outputs": [],
            "source": [],
        }));
    }
    json!({
        "cells": cells,
        "metadata": {
            "kernelspec": { "display_name": "Python 3", "language": "python", "name": "python3" },
            "language_info": { "name": "python" }
        },
        "nbformat": 4,
        "nbformat_minor": 5
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shelf::PlannedSection;

    fn planned(position: i32, title: &str, gpu: bool) -> PlannedSection {
        PlannedSection {
            experiment: Uuid::from_u128(u128::from(position.unsigned_abs()) + 1),
            position,
            title: title.to_owned(),
            aim: format!("Aim of {title}"),
            instructions: String::new(),
            gpu,
        }
    }

    #[test]
    fn the_notebook_starts_empty_with_one_headed_section_per_experiment_in_order() {
        let plan = LabPlan {
            version: 1,
            assignment: None,
            due_at: None,
            experiments: vec![planned(1, "Train", true), planned(0, "Load data", false)],
        };
        let sections = sections_of(&plan);
        let headings: Vec<&str> = sections
            .iter()
            .map(|section| section.heading.as_str())
            .collect();
        assert_eq!(headings, ["Experiment 1: Load data", "Experiment 2: Train"]);
        let notebook = skeleton("Vision lab", &sections);
        let cells: Vec<&Value> = notebook["cells"].as_array().into_iter().flatten().collect();
        assert_eq!(cells.len(), 1 + 2 * sections.len());
        let code: Vec<&&Value> = cells
            .iter()
            .filter(|cell| cell["cell_type"] == "code")
            .collect();
        assert_eq!(code.len(), 2);
        assert!(code.iter().all(|cell| cell["source"] == json!([])));
        assert_eq!(cells[1]["source"][0], "## Experiment 1: Load data\n");
        assert_eq!(
            cells[3]["metadata"]["studio"]["experiment"],
            json!(Uuid::from_u128(2))
        );
    }
}
