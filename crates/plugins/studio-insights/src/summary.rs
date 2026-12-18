use std::collections::BTreeMap;
use std::num::NonZeroU32;

use futures::TryStreamExt;
use serde::Serialize;
use sqlx::PgPool;
use studio_plugin::events::NotificationRequested;
use studio_plugin::{PluginState, UserId};
use studio_ports::inference::{
    ChatMessage, ChatRequest, InferenceBackend, ModelKind, Role, StreamEvent, Thinking, Tier,
};
use time::format_description::well_known::Iso8601;
use time::{Date, Duration};

use crate::filter::Filter;
use crate::refresh::InsightsError;
use crate::report;
use crate::store;

const SUMMARY_TOPIC: &str = "insights.weekly_summary";
const MAX_TOKENS: NonZeroU32 = match NonZeroU32::new(1_500) {
    Some(tokens) => tokens,
    None => NonZeroU32::MIN,
};
const QUIET_WEEK: &str = "Nobody used the studio this week, so there is nothing to summarise.";
const INSTRUCTIONS: &str = "You are an analyst for REVA University's AI Studio, writing for university management. \
You are given aggregated figures for one week and the week before, as JSON. They describe how students, faculty and \
researchers used the studio; they contain no people and no conversations. Write the weekly summary: at most eight short \
bullet points on the main trends and on anything unusual, such as a sharp rise or drop, a high error rate, slow responses, \
or labs that many students start but do not finish. Compare with the previous week and quote the figures you rely on. \
End with one line of suggested actions. Use only the figures given and never invent numbers. Plain English, no preamble, \
no headings.";

pub(crate) fn last_full_week(today: Date) -> Date {
    let monday = today.saturating_sub(Duration::days(i64::from(
        today.weekday().number_days_from_monday(),
    )));
    monday.saturating_sub(Duration::days(7))
}

#[derive(Serialize)]
pub(crate) struct ModelFigures {
    model: String,
    requests: i64,
    error_rate: Option<f64>,
    tokens: i64,
    p50_ms: Option<f64>,
    p95_ms: Option<f64>,
}

#[derive(Serialize)]
pub(crate) struct LabFigures {
    lab: String,
    starts: i64,
    completions: i64,
    students: i64,
    abandoned: i64,
}

#[derive(Serialize)]
pub(crate) struct DepartmentFigures {
    department: String,
    chat_turns: i64,
}

#[derive(Serialize)]
pub(crate) struct WeekFigures {
    week_starting: String,
    active_people: i64,
    new_people: i64,
    sign_ins: i64,
    gpu_hours: f64,
    chat_turns: i64,
    model_requests: i64,
    lab_starts: i64,
    lab_completions: i64,
    students_starting_labs: i64,
    students_completing_labs: i64,
    finetune_runs: i64,
    finetune_succeeded: i64,
    finetune_failed: i64,
    models: Vec<ModelFigures>,
    busiest_labs: Vec<LabFigures>,
    chat_by_department: Vec<DepartmentFigures>,
}

async fn week_figures(pool: &PgPool, week: Date) -> Result<WeekFigures, sqlx::Error> {
    let filter = Filter::everyone(week, week.saturating_add(Duration::days(6)));
    let (totals, labs, lab_totals, models, departments, researchers) = futures::try_join!(
        store::totals(pool, &filter),
        store::labs(pool, &filter),
        store::lab_totals(pool, &filter),
        report::model_reports(pool, &filter),
        store::chat_by_department(pool, &filter),
        store::researchers(pool, &filter),
    )?;
    Ok(WeekFigures {
        week_starting: week.to_string(),
        active_people: totals.active_users,
        new_people: totals.new_users,
        sign_ins: totals.sessions,
        gpu_hours: (totals.gpu_hours * 10.0).round() / 10.0,
        chat_turns: totals.chat_turns,
        model_requests: totals.requests,
        lab_starts: lab_totals.starts,
        lab_completions: lab_totals.completions,
        students_starting_labs: lab_totals.students_started,
        students_completing_labs: lab_totals.students_completed,
        finetune_runs: researchers.iter().map(|row| row.finetune_runs).sum(),
        finetune_succeeded: researchers.iter().map(|row| row.finetune_succeeded).sum(),
        finetune_failed: researchers.iter().map(|row| row.finetune_failed).sum(),
        models: models
            .into_iter()
            .map(|model| ModelFigures {
                tokens: model.usage.input_tokens + model.usage.output_tokens,
                model: model.usage.model,
                requests: model.usage.requests,
                error_rate: model.usage.error_rate,
                p50_ms: model.p50_ms.map(f64::round),
                p95_ms: model.p95_ms.map(f64::round),
            })
            .collect(),
        busiest_labs: labs
            .into_iter()
            .take(5)
            .map(|lab| LabFigures {
                lab: lab.title,
                starts: lab.starts,
                completions: lab.completions,
                students: lab.students,
                abandoned: lab.abandoned,
            })
            .collect(),
        chat_by_department: departments
            .into_iter()
            .take(8)
            .map(|department| DepartmentFigures {
                department: department.department,
                chat_turns: department.chat_turns,
            })
            .collect(),
    })
}

#[derive(Serialize)]
pub(crate) struct Figures {
    this_week: WeekFigures,
    previous_week: WeekFigures,
}

pub(crate) fn prompt(figures: &Figures) -> Result<Vec<ChatMessage>, serde_json::Error> {
    Ok(vec![
        ChatMessage {
            role: Role::System,
            content: INSTRUCTIONS.to_owned(),
            images: Vec::new(),
        },
        ChatMessage {
            role: Role::User,
            content: format!(
                "Figures for the week starting {} (Monday, India time), with the previous week:\n{}",
                figures.this_week.week_starting,
                serde_json::to_string_pretty(figures)?
            ),
            images: Vec::new(),
        },
    ])
}

pub(crate) fn without_thinking(answer: &str) -> String {
    let mut text = answer;
    while let Some(start) = text.find("<think>") {
        match text[start..].find("</think>") {
            Some(end) => {
                return format!(
                    "{}{}",
                    &text[..start],
                    without_thinking(&text[start + end + "</think>".len()..])
                )
                .trim()
                .to_owned();
            }
            None => text = &text[..start],
        }
    }
    text.trim().to_owned()
}

pub(crate) async fn write(
    state: &PluginState,
    inference: &dyn InferenceBackend,
    week: &str,
) -> Result<(), InsightsError> {
    let week = Date::parse(week, &Iso8601::DATE)
        .map_err(|_| InsightsError::Invalid(format!("{week:?} is not a week start")))?;
    let pool = state.db.pool();
    let figures = Figures {
        this_week: week_figures(pool, week).await?,
        previous_week: week_figures(pool, week.saturating_sub(Duration::days(7))).await?,
    };
    let mut written_by = String::new();
    let summary = if figures.this_week.active_people == 0 {
        QUIET_WEEK.to_owned()
    } else {
        let model = inference
            .models(Tier::Researcher)
            .await?
            .into_iter()
            .find(|model| model.kind == ModelKind::Chat)
            .ok_or_else(|| {
                InsightsError::Invalid("no researcher chat model is configured".to_owned())
            })?
            .id;
        written_by = model.as_str().to_owned();
        let stream = inference
            .chat(
                Tier::Researcher,
                ChatRequest {
                    model,
                    messages: prompt(&figures)?,
                    max_tokens: MAX_TOKENS,
                    thinking: Thinking::ModelDefault,
                    user: None,
                },
            )
            .await?;
        let answer: Vec<StreamEvent> = stream.try_collect().await?;
        let text: String = answer
            .into_iter()
            .filter_map(|event| match event {
                StreamEvent::Token(text) => Some(text),
                StreamEvent::Finished(_) => None,
            })
            .collect();
        without_thinking(&text)
    };
    if summary.is_empty() {
        return Err(InsightsError::Invalid(
            "the researcher model returned an empty summary".to_owned(),
        ));
    }
    store::save_summary(
        pool,
        week,
        &written_by,
        &summary,
        &serde_json::to_value(&figures)?,
        state.clock.now(),
    )
    .await?;
    for subscriber in store::summary_subscribers(pool).await? {
        state.publish(&NotificationRequested {
            recipient: UserId::from_uuid(subscriber),
            topic: SUMMARY_TOPIC,
            reference: week.to_string(),
            facts: BTreeMap::from([("week", week.to_string()), ("summary", summary.clone())]),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet(week: &str) -> WeekFigures {
        WeekFigures {
            week_starting: week.to_owned(),
            active_people: 3,
            new_people: 1,
            sign_ins: 4,
            gpu_hours: 2.5,
            chat_turns: 9,
            model_requests: 12,
            lab_starts: 2,
            lab_completions: 1,
            students_starting_labs: 2,
            students_completing_labs: 1,
            finetune_runs: 0,
            finetune_succeeded: 0,
            finetune_failed: 0,
            models: Vec::new(),
            busiest_labs: Vec::new(),
            chat_by_department: Vec::new(),
        }
    }

    #[test]
    fn the_summary_covers_the_last_monday_to_sunday() -> Result<(), time::error::Parse> {
        let thursday = Date::parse("2026-12-03", &Iso8601::DATE)?;
        let monday = Date::parse("2026-11-30", &Iso8601::DATE)?;
        assert_eq!(last_full_week(thursday).to_string(), "2026-11-23");
        assert_eq!(last_full_week(monday).to_string(), "2026-11-23");
        Ok(())
    }

    #[test]
    fn the_prompt_carries_only_figures() -> Result<(), serde_json::Error> {
        let messages = prompt(&Figures {
            this_week: quiet("2026-11-23"),
            previous_week: quiet("2026-11-16"),
        })?;
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].role, Role::System);
        let figures = messages[1]
            .content
            .split_once('\n')
            .map(|(_, json)| json)
            .unwrap_or_default();
        let value: serde_json::Value = serde_json::from_str(figures)?;
        let keys: Vec<&String> = value["this_week"]
            .as_object()
            .map(|object| object.keys().collect())
            .unwrap_or_default();
        assert!(
            keys.iter()
                .all(|key| !key.contains("name") && !key.contains("email"))
        );
        assert!(!messages[1].content.contains('@'));
        Ok(())
    }

    #[test]
    fn reasoning_is_dropped_from_the_answer() {
        assert_eq!(
            without_thinking("<think>count the rows</think>\n- Use rose 20%."),
            "- Use rose 20%."
        );
        assert_eq!(without_thinking("- Fine.\n<think>unfinished"), "- Fine.");
        assert_eq!(without_thinking("  plain  "), "plain");
    }
}
