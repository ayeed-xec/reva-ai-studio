use std::fmt;
use std::time::Duration;

use super::{LabState, Report};
use crate::scenario::Seconds;

impl fmt::Display for Report {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            formatter,
            "Class of {} at {}, {} rounds per student",
            self.class_size, self.host, self.rounds
        )?;
        match &self.lab {
            LabState::NotRequested => writeln!(formatter, "Lab flow: not requested")?,
            LabState::Skipped { absent_route } => writeln!(
                formatter,
                "Lab flow: skipped, {absent_route} is not served by this host yet"
            )?,
            LabState::Run { id } => writeln!(formatter, "Lab flow: lab {id}")?,
        }
        writeln!(
            formatter,
            "\n{:<10}{:>9}{:>10}{:>10}{:>10}{:>13}{:>13}{:>12}{:>12}",
            "flow",
            "requests",
            "success",
            "p50",
            "p95",
            "first p50",
            "first p95",
            "queue p50",
            "queue p95"
        )?;
        for summary in &self.flows {
            writeln!(
                formatter,
                "{:<10}{:>9}{:>10}{:>10}{:>10}{:>13}{:>13}{:>12}{:>12}",
                summary.flow.to_string(),
                summary.requests,
                summary.success_rate(),
                shown(summary.duration.map(|spread| spread.p50)),
                shown(summary.duration.map(|spread| spread.p95)),
                shown(summary.first_token.map(|spread| spread.p50)),
                shown(summary.first_token.map(|spread| spread.p95)),
                shown(summary.queue_wait.map(|spread| spread.p50)),
                shown(summary.queue_wait.map(|spread| spread.p95)),
            )?;
        }
        for summary in self
            .flows
            .iter()
            .filter(|summary| !summary.failures.is_empty())
        {
            writeln!(formatter, "\n{} failures:", summary.flow)?;
            for (reason, count) in &summary.failures {
                writeln!(formatter, "  {count} × {reason}")?;
            }
        }
        writeln!(formatter)?;
        for check in &self.checks {
            let verdict = if check.passed { "pass" } else { "FAIL" };
            writeln!(formatter, "{verdict}  {}", check.rule)?;
        }
        let failed = self.checks.iter().filter(|check| !check.passed).count();
        if failed == 0 {
            writeln!(formatter, "\nResult: every threshold met")
        } else {
            writeln!(
                formatter,
                "\nResult: {failed} of {} thresholds missed",
                self.checks.len()
            )
        }
    }
}

fn shown(duration: Option<Duration>) -> String {
    duration.map_or_else(
        || "-".to_owned(),
        |duration| Seconds::from(duration).to_string(),
    )
}
