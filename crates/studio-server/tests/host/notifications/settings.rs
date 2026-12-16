use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_auth::persona::Persona;

use super::studio;
use crate::support::TestResult;

fn email_with_quiet_hours(from_minute: u16, until_minute: u16) -> Value {
    json!({
        "channel": "email",
        "teams_channel": null,
        "quiet_hours": { "from_minute": from_minute, "until_minute": until_minute },
        "utc_offset_minutes": 330,
    })
}

#[tokio::test]
async fn a_person_starts_with_email_and_no_quiet_hours() -> TestResult {
    let studio = studio().await?;
    let asha = studio
        .person("Asha Rao", Some("asha.rao@example.org"))
        .await?;

    let answer = studio
        .as_person(asha, Method::GET, "/api/notifications/preferences", None)
        .await?;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(
        answer.json()?,
        json!({
            "channel": "email",
            "teams_channel": null,
            "quiet_hours": null,
            "utc_offset_minutes": 0,
            "teams_channels": ["gpu-operations"],
            "email_ready": true,
        })
    );
    Ok(())
}

#[tokio::test]
async fn keeps_a_persons_quiet_hours() -> TestResult {
    let studio = studio().await?;
    let asha = studio
        .person("Asha Rao", Some("asha.rao@example.org"))
        .await?;

    let saved = studio
        .as_person(
            asha,
            Method::PUT,
            "/api/notifications/preferences",
            Some(&email_with_quiet_hours(1320, 420)),
        )
        .await?;
    let read = studio
        .as_person(asha, Method::GET, "/api/notifications/preferences", None)
        .await?;

    assert_eq!(saved.status, StatusCode::OK);
    assert_eq!(read.json()?, saved.json()?);
    assert_eq!(
        read.json()?["quiet_hours"],
        json!({ "from_minute": 1320, "until_minute": 420 })
    );
    assert_eq!(read.json()?["utc_offset_minutes"], 330);
    Ok(())
}

#[tokio::test]
async fn refuses_quiet_hours_that_start_and_end_together() -> TestResult {
    let studio = studio().await?;
    let asha = studio
        .person("Asha Rao", Some("asha.rao@example.org"))
        .await?;

    let answer = studio
        .as_person(
            asha,
            Method::PUT,
            "/api/notifications/preferences",
            Some(&email_with_quiet_hours(420, 420)),
        )
        .await?;

    assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        answer.json()?["message"],
        "Quiet hours must start and end at different times."
    );
    Ok(())
}

#[tokio::test]
async fn refuses_a_teams_channel_this_server_has_not_set_up() -> TestResult {
    let studio = studio().await?;
    let asha = studio
        .person("Asha Rao", Some("asha.rao@example.org"))
        .await?;

    let answer = studio
        .as_person(
            asha,
            Method::PUT,
            "/api/notifications/preferences",
            Some(&json!({
                "channel": "teams",
                "teams_channel": "faculty-ai",
                "quiet_hours": null,
                "utc_offset_minutes": 0,
            })),
        )
        .await?;

    assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        answer.json()?["message"],
        "Teams channel faculty-ai is not set up on this server. Choose one of: gpu-operations."
    );
    Ok(())
}

#[tokio::test]
async fn an_admin_writes_and_rewrites_templates() -> TestResult {
    let studio = studio().await?;
    studio.add_released_template().await?;
    let rewritten = studio
        .as_admin(
            Method::PUT,
            "/api/notifications/templates/grading.released",
            Some(&json!({ "subject": "{{lab}} is graded", "body": "Score: {{score}}." })),
        )
        .await?;
    studio
        .as_admin(
            Method::PUT,
            "/api/notifications/templates/booking.confirmed",
            Some(&json!({ "subject": "Booking confirmed", "body": "{{slot}} is yours." })),
        )
        .await?;

    let list = studio
        .as_admin(Method::GET, "/api/notifications/templates", None)
        .await?
        .json()?;

    assert_eq!(rewritten.status, StatusCode::OK);
    let topics: Vec<&str> = list["templates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|template| template["topic"].as_str())
        .collect();
    assert_eq!(
        topics,
        [
            "booking.confirmed",
            "datasets.ready",
            "datasets.storage_decided",
            "decisions.batch_join_added",
            "decisions.batch_join_declined",
            "decisions.block_created",
            "decisions.grades_released",
            "decisions.mentor_message",
            "decisions.practice_approved",
            "decisions.practice_declined",
            "decisions.reservation_approved",
            "decisions.reservation_cancelled",
            "decisions.reservation_declined",
            "decisions.seat_given_away",
            "decisions.turn_moved",
            "decisions.turn_soon",
            "decisions.turn_stranded",
            "finetune.run_finished",
            "gateway.budget_warning",
            "grading.released",
            "insights.weekly_report",
            "insights.weekly_summary",
            "models.request_decided",
            "notifications.test",
            "people.request_decided",
            "teaching.due_soon",
            "teaching.grades_released",
            "teaching.new_lab",
        ]
    );
    assert_eq!(list["templates"][19]["subject"], "{{lab}} is graded");
    Ok(())
}

#[tokio::test]
async fn refuses_a_template_it_could_not_fill() -> TestResult {
    let studio = studio().await?;

    let unclosed = studio
        .as_admin(
            Method::PUT,
            "/api/notifications/templates/grading.released",
            Some(&json!({ "subject": "Grade for {{lab", "body": "Score: {{score}}." })),
        )
        .await?;
    let no_plugin = studio
        .as_admin(
            Method::PUT,
            "/api/notifications/templates/released",
            Some(&json!({ "subject": "Grade released", "body": "Score: {{score}}." })),
        )
        .await?;

    assert_eq!(unclosed.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        unclosed.json()?["message"],
        "A placeholder is not closed. Write placeholders as {{name}}."
    );
    assert_eq!(no_plugin.status, StatusCode::UNPROCESSABLE_ENTITY);
    Ok(())
}

#[tokio::test]
async fn every_persona_sets_preferences_and_only_admins_see_templates_and_the_log() -> TestResult {
    let studio = studio().await?;
    for persona in [
        Persona::Student,
        Persona::Faculty,
        Persona::Researcher,
        Persona::Admin,
    ] {
        let cookie = studio.host.sign_in(persona).await?;
        let admin = persona == Persona::Admin;

        for (path, allowed) in [
            ("/api/notifications/preferences", true),
            ("/api/notifications/templates", admin),
            ("/api/notifications/deliveries", admin),
        ] {
            let answer = studio
                .host
                .send_as(&cookie, Method::GET, path, None)
                .await?;
            let expected = if allowed {
                StatusCode::OK
            } else {
                StatusCode::FORBIDDEN
            };
            assert_eq!(answer.status, expected, "{persona:?} {path}");
        }
    }
    Ok(())
}
