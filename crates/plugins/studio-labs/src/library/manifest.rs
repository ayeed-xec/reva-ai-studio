use serde::{Deserialize, Serialize};

pub const POINTS_OUT_OF: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "labs_library_status", rename_all = "snake_case")]
pub enum Status {
    Ready,
    Planned,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Track {
    #[serde(rename = "cpu", alias = "CPU", alias = "Cpu")]
    Cpu,
    #[serde(rename = "gpu", alias = "GPU", alias = "Gpu")]
    Gpu,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dataset {
    pub name: String,
    pub source_url: String,
    pub licence: String,
    pub library_slug: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Criterion {
    pub criterion: String,
    pub points: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibraryManifest {
    pub id: String,
    pub title: String,
    pub version: u32,
    pub status: Status,
    pub track: Track,
    pub domain: String,
    #[serde(default)]
    pub modality: String,
    pub year: u32,
    pub level: String,
    #[serde(default)]
    pub time: String,
    pub courses: Vec<String>,
    #[serde(default)]
    pub course_mapping: String,
    #[serde(default)]
    pub program: String,
    #[serde(default)]
    pub dataset: Option<Dataset>,
    #[serde(default)]
    pub objective: String,
    #[serde(default)]
    pub steps: Vec<String>,
    #[serde(default)]
    pub expected_output: String,
    #[serde(default)]
    pub assessment: Vec<Criterion>,
}

pub fn is_library_id(id: &str) -> bool {
    let mut chars = id.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && id.len() <= 40
}

fn is_dataset_slug(slug: &str) -> bool {
    let mut chars = slug.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && slug.len() <= 63
}

#[derive(Default)]
struct Check {
    problems: Vec<String>,
}

impl Check {
    fn text(&mut self, field: &str, value: &str, max: usize, required: bool) {
        let length = value.trim().chars().count();
        if required && length == 0 {
            self.problems
                .push(format!("manifest.json has no {field}. Add it."));
        } else if length > max {
            self.problems.push(format!(
                "The {field} in manifest.json is longer than {max} characters. Shorten it."
            ));
        }
    }

    fn require(&mut self, holds: bool, problem: &str) {
        if !holds {
            self.problems.push(problem.to_owned());
        }
    }
}

impl LibraryManifest {
    pub fn problems(&self) -> Vec<String> {
        let ready = self.status == Status::Ready;
        let mut check = Check::default();
        check.require(
            is_library_id(&self.id),
            "The id in manifest.json must be 1 to 40 letters, digits, '-' or '_', starting with a letter or digit, such as CV-01.",
        );
        check.require(
            self.version > 0 && i32::try_from(self.version).is_ok(),
            "The version in manifest.json must be a whole number from 1 up.",
        );
        check.require(
            (1..=6).contains(&self.year),
            "The year in manifest.json must be a year of study from 1 to 6.",
        );
        check.text("title", &self.title, 120, true);
        check.text("domain", &self.domain, 80, true);
        check.text("level", &self.level, 80, true);
        check.text("modality", &self.modality, 80, ready);
        check.text("time", &self.time, 80, ready);
        check.text("program", &self.program, 120, false);
        check.text("course mapping", &self.course_mapping, 4000, false);
        check.text("objective", &self.objective, 2000, ready);
        check.text("expected output", &self.expected_output, 4000, ready);
        check.require(
            !self.courses.is_empty(),
            "manifest.json has no courses. List at least one course code.",
        );
        for course in &self.courses {
            check.text("course", course, 40, true);
        }
        check.require(
            !ready || !self.steps.is_empty(),
            "manifest.json has no steps. List the steps students follow.",
        );
        for step in &self.steps {
            check.text("step", step, 2000, true);
        }
        if let Some(dataset) = &self.dataset {
            check.text("dataset name", &dataset.name, 120, true);
            check.text("dataset licence", &dataset.licence, 120, true);
            let url = dataset.source_url.trim();
            check.require(
                (url.starts_with("https://") || url.starts_with("http://")) && url.len() <= 500,
                "The dataset source_url in manifest.json must be a web address starting with https://.",
            );
            check.require(
                is_dataset_slug(&dataset.library_slug),
                "The dataset library_slug in manifest.json must be the Dataset library slug: lowercase letters, digits and hyphens, such as tiny-shapes.",
            );
        }
        for criterion in &self.assessment {
            check.text("assessment criterion", &criterion.criterion, 500, true);
        }
        let total = self.assessment.iter().fold(0_u32, |total, criterion| {
            total.saturating_add(criterion.points)
        });
        if (ready || !self.assessment.is_empty()) && total != POINTS_OUT_OF {
            check.problems.push(format!(
                "The assessment in manifest.json awards {total} marks; it must add up to {POINTS_OUT_OF}."
            ));
        }
        check.problems
    }

    pub fn summary(&self) -> String {
        self.objective.trim().chars().take(2000).collect()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;

    pub(crate) fn ready_manifest(id: &str, version: u32) -> Value {
        json!({
            "id": id,
            "title": "Sorting tiny shapes",
            "version": version,
            "status": "ready",
            "track": "CPU",
            "domain": "Computer vision",
            "modality": "Images",
            "year": 2,
            "level": "Beginner",
            "time": "90 minutes",
            "courses": ["DEMO101"],
            "course_mapping": "Unit 2: classifying with nearest neighbours",
            "program": "B.Tech (sample)",
            "dataset": {
                "name": "Tiny shapes",
                "source_url": "https://example.org/tiny-shapes",
                "licence": "CC0-1.0",
                "library_slug": "tiny-shapes"
            },
            "objective": "Sort small drawings of shapes into circles and squares.",
            "steps": ["Load the shapes.", "Fit a nearest-neighbour model.", "Report the accuracy."],
            "expected_output": "An accuracy above 0.9 printed on the last line.",
            "assessment": [
                {"criterion": "Model trains", "points": 4},
                {"criterion": "Accuracy reported", "points": 6}
            ]
        })
    }

    fn parsed(value: Value) -> Result<LibraryManifest, serde_json::Error> {
        serde_json::from_value(value)
    }

    #[test]
    fn a_complete_ready_manifest_has_no_problems() -> Result<(), serde_json::Error> {
        let manifest = parsed(ready_manifest("DEMO-01", 1))?;

        assert_eq!(manifest.track, Track::Cpu);
        assert_eq!(manifest.problems(), Vec::<String>::new());
        Ok(())
    }

    #[test]
    fn a_planned_manifest_needs_only_what_faculty_filter_by() -> Result<(), serde_json::Error> {
        let manifest = parsed(json!({
            "id": "DEMO-09",
            "title": "Later",
            "version": 1,
            "status": "planned",
            "track": "GPU",
            "domain": "Language",
            "year": 3,
            "level": "Advanced",
            "courses": ["DEMO301"]
        }))?;

        assert_eq!(manifest.problems(), Vec::<String>::new());
        Ok(())
    }

    #[test]
    fn the_assessment_adds_up_to_ten() -> Result<(), serde_json::Error> {
        let mut value = ready_manifest("DEMO-01", 1);
        value["assessment"] = json!([{"criterion": "Everything", "points": 7}]);

        assert_eq!(
            parsed(value)?.problems(),
            ["The assessment in manifest.json awards 7 marks; it must add up to 10."]
        );
        Ok(())
    }

    #[test]
    fn a_ready_lab_needs_its_teaching_text() -> Result<(), serde_json::Error> {
        let mut value = ready_manifest("DEMO-01", 1);
        value["objective"] = json!("");
        value["steps"] = json!([]);

        assert_eq!(
            parsed(value)?.problems(),
            [
                "manifest.json has no objective. Add it.",
                "manifest.json has no steps. List the steps students follow."
            ]
        );
        Ok(())
    }

    #[test]
    fn dataset_slugs_match_the_dataset_library() -> Result<(), serde_json::Error> {
        let mut value = ready_manifest("DEMO-01", 1);
        value["dataset"]["library_slug"] = json!("Tiny Shapes");

        assert_eq!(parsed(value)?.problems().len(), 1);
        Ok(())
    }

    #[test]
    fn unknown_fields_are_refused_so_typos_are_caught() {
        let mut value = ready_manifest("DEMO-01", 1);
        value["objectve"] = json!("typo");

        assert!(parsed(value).is_err());
    }
}
