use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_ports::identity::EmailAddress;
use studio_ports::notifier::{ChannelName, Notification, NotifyError, Recipient};
use studio_server::runner::{JobOutcome, backoff};

use super::{studio, studio_sending_mail};
use crate::support::TestResult;

fn unavailable() -> NotifyError {
    NotifyError::Unavailable("the mail server timed out".to_owned())
}

fn only(log: &[Value]) -> Result<&Value, String> {
    match log {
        [entry] => Ok(entry),
        _ => Err(format!("expected one delivery, found {}", log.len())),
    }
}

#[tokio::test]
async fn a_failed_delivery_is_retried_and_never_blocks_the_action_that_caused_it() -> TestResult {
    let studio = studio().await?;
    studio.add_released_template().await?;
    let asha = studio
        .person("Asha Rao", Some("asha.rao@example.org"))
        .await?;
    studio
        .notifier
        .faults()
        .delay_each_call(Duration::from_secs(30));
    studio.notifier.faults().fail_every_call(unavailable());

    let released = tokio::time::timeout(
        Duration::from_secs(1),
        studio.release_grade(asha, "submission-81"),
    )
    .await??;

    assert_eq!(released.status, StatusCode::ACCEPTED);
    studio.notifier.faults().heal();
    studio.notifier.faults().fail_next_call(unavailable());
    assert!(matches!(
        studio.next_attempt().await?,
        JobOutcome::Retrying { .. }
    ));
    let log = studio.log().await?;
    let retrying = only(&log)?;
    assert_eq!(retrying["state"], "retrying");
    assert_eq!(retrying["attempts"], 1);
    assert!(
        retrying["last_error"]
            .as_str()
            .unwrap_or_default()
            .contains("the mail server timed out")
    );

    studio.host.clock.advance(backoff(1));
    assert!(matches!(
        studio.next_attempt().await?,
        JobOutcome::Succeeded(_)
    ));
    assert_eq!(
        studio.notifier.sent(),
        [Notification {
            recipient: Recipient::Email(EmailAddress::new("asha.rao@example.org")?),
            subject: "Grade released for Intro to NumPy".to_owned(),
            body: "You scored 18 of 20 on Intro to NumPy.".to_owned(),
        }]
    );
    let log = studio.log().await?;
    let delivered = only(&log)?;
    assert_eq!(delivered["state"], "delivered");
    assert_eq!(delivered["attempts"], 2);
    assert_eq!(delivered["last_error"], Value::Null);
    assert_eq!(delivered["subject"], "Grade released for Intro to NumPy");
    Ok(())
}

#[tokio::test]
async fn gives_up_after_the_last_attempt_and_says_why() -> TestResult {
    let studio = studio().await?;
    studio.add_released_template().await?;
    let asha = studio
        .person("Asha Rao", Some("asha.rao@example.org"))
        .await?;
    studio.notifier.faults().fail_every_call(unavailable());

    studio.release_grade(asha, "submission-81").await?;
    for attempt in 1..10 {
        assert!(matches!(
            studio.next_attempt().await?,
            JobOutcome::Retrying { .. }
        ));
        studio.host.clock.advance(backoff(attempt));
    }
    studio.next_attempt().await?;

    let log = studio.log().await?;
    let failed = only(&log)?;
    assert_eq!(failed["state"], "failed");
    assert_eq!(failed["attempts"], 10);
    assert!(
        failed["last_error"]
            .as_str()
            .unwrap_or_default()
            .contains("the mail server timed out")
    );
    assert_eq!(studio.notifier.sent().len(), 0);
    Ok(())
}

#[tokio::test]
async fn a_refused_message_is_not_retried() -> TestResult {
    let studio = studio().await?;
    studio.add_released_template().await?;
    let asha = studio
        .person("Asha Rao", Some("asha.rao@example.org"))
        .await?;
    studio
        .notifier
        .faults()
        .fail_next_call(NotifyError::Rejected("550 no such mailbox".to_owned()));

    studio.release_grade(asha, "submission-81").await?;
    studio.next_attempt().await?;
    studio.host.clock.advance(time::Duration::hours(1));

    assert_eq!(studio.runner.tick().await?, None);
    let log = studio.log().await?;
    let failed = only(&log)?;
    assert_eq!(failed["state"], "failed");
    assert_eq!(failed["attempts"], 1);
    Ok(())
}

#[tokio::test]
async fn waits_for_a_template_and_delivers_once_an_admin_adds_it() -> TestResult {
    let studio = studio().await?;
    let asha = studio
        .person("Asha Rao", Some("asha.rao@example.org"))
        .await?;

    studio.release_grade(asha, "submission-81").await?;
    assert!(matches!(
        studio.next_attempt().await?,
        JobOutcome::Retrying { .. }
    ));
    let log = studio.log().await?;
    assert!(
        only(&log)?["last_error"]
            .as_str()
            .unwrap_or_default()
            .starts_with("There is no template for grading.released yet.")
    );
    studio.add_released_template().await?;
    studio.host.clock.advance(backoff(1));

    assert!(matches!(
        studio.next_attempt().await?,
        JobOutcome::Succeeded(_)
    ));
    assert_eq!(studio.notifier.sent().len(), 1);
    Ok(())
}

#[tokio::test]
async fn holds_a_notification_until_the_persons_quiet_hours_end() -> TestResult {
    let studio = studio().await?;
    studio.add_released_template().await?;
    let asha = studio
        .person("Asha Rao", Some("asha.rao@example.org"))
        .await?;
    let quiet_at_night_in_india = json!({
        "channel": "email",
        "teams_channel": null,
        "quiet_hours": { "from_minute": 1320, "until_minute": 420 },
        "utc_offset_minutes": 330,
    });
    studio
        .as_person(
            asha,
            Method::PUT,
            "/api/notifications/preferences",
            Some(&quiet_at_night_in_india),
        )
        .await?;
    studio
        .host
        .clock
        .advance(time::Duration::hours(8) + time::Duration::minutes(30));

    studio.release_grade(asha, "submission-81").await?;
    studio.log_with(1).await?;
    studio
        .host
        .clock
        .advance(time::Duration::hours(7) + time::Duration::minutes(59));

    assert_eq!(studio.runner.tick().await?, None);
    studio.host.clock.advance(time::Duration::minutes(1));
    assert!(matches!(
        studio.next_attempt().await?,
        JobOutcome::Succeeded(_)
    ));
    assert_eq!(studio.notifier.sent().len(), 1);
    Ok(())
}

#[tokio::test]
async fn posts_to_the_teams_channel_a_person_chose() -> TestResult {
    let studio = studio().await?;
    studio.add_released_template().await?;
    let asha = studio.person("Asha Rao", None).await?;
    studio
        .as_person(
            asha,
            Method::PUT,
            "/api/notifications/preferences",
            Some(&json!({
                "channel": "teams",
                "teams_channel": "gpu-operations",
                "quiet_hours": null,
                "utc_offset_minutes": 0,
            })),
        )
        .await?;

    studio.release_grade(asha, "submission-81").await?;
    studio.next_attempt().await?;

    let sent = studio.notifier.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent.first().map(|notification| &notification.recipient),
        Some(&Recipient::Channel(ChannelName::new("gpu-operations")?))
    );
    Ok(())
}

#[tokio::test]
async fn sends_nothing_to_a_person_who_muted_notifications() -> TestResult {
    let studio = studio().await?;
    studio.add_released_template().await?;
    let asha = studio
        .person("Asha Rao", Some("asha.rao@example.org"))
        .await?;
    studio
        .as_person(
            asha,
            Method::PUT,
            "/api/notifications/preferences",
            Some(&json!({
                "channel": "muted",
                "teams_channel": null,
                "quiet_hours": null,
                "utc_offset_minutes": 0,
            })),
        )
        .await?;

    studio.release_grade(asha, "submission-81").await?;
    tokio::time::sleep(Duration::from_millis(200)).await;

    assert_eq!(studio.runner.tick().await?, None);
    assert_eq!(studio.log().await?.len(), 0);
    Ok(())
}

#[tokio::test]
async fn the_same_request_twice_is_delivered_once() -> TestResult {
    let studio = studio().await?;
    studio.add_released_template().await?;
    let asha = studio
        .person("Asha Rao", Some("asha.rao@example.org"))
        .await?;

    studio.release_grade(asha, "submission-81").await?;
    studio.release_grade(asha, "submission-81").await?;
    studio.next_attempt().await?;
    tokio::time::sleep(Duration::from_millis(200)).await;

    assert_eq!(studio.runner.tick().await?, None);
    assert_eq!(studio.log().await?.len(), 1);
    assert_eq!(studio.notifier.sent().len(), 1);
    Ok(())
}

#[tokio::test]
async fn records_a_person_without_an_email_address_as_failed() -> TestResult {
    let studio = studio().await?;
    studio.add_released_template().await?;
    let asha = studio.person("Asha Rao", None).await?;

    studio.release_grade(asha, "submission-81").await?;

    let log = studio.log_with(1).await?;
    let failed = only(&log)?;
    assert_eq!(failed["state"], "failed");
    assert_eq!(failed["recipient_name"], "Asha Rao");
    assert_eq!(failed["address"], Value::Null);
    assert!(
        failed["last_error"]
            .as_str()
            .unwrap_or_default()
            .starts_with("Asha Rao has no email address on record.")
    );
    assert_eq!(studio.runner.tick().await?, None);
    Ok(())
}

#[tokio::test]
async fn sends_a_test_message_at_once_even_in_quiet_hours() -> TestResult {
    let studio = studio().await?;
    let asha = studio
        .person("Asha Rao", Some("asha.rao@example.org"))
        .await?;
    studio
        .as_person(
            asha,
            Method::PUT,
            "/api/notifications/preferences",
            Some(&json!({
                "channel": "email",
                "teams_channel": null,
                "quiet_hours": { "from_minute": 0, "until_minute": 1439 },
                "utc_offset_minutes": 0,
            })),
        )
        .await?;

    let answer = studio
        .as_person(asha, Method::POST, "/api/notifications/test", None)
        .await?;
    studio.next_attempt().await?;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.json()?, json!({ "channel": "email" }));
    let sent = studio.notifier.sent();
    assert_eq!(
        sent.iter()
            .map(|notification| (notification.subject.as_str(), notification.body.as_str()))
            .collect::<Vec<_>>(),
        [(
            "A test message from REVA AI Studio",
            "This is the test you asked for. If you can read it, notifications reach you by email."
        )]
    );
    Ok(())
}

#[tokio::test]
async fn refuses_a_test_when_there_is_nowhere_to_send_it() -> TestResult {
    let muted_studio = studio().await?;
    let asha = muted_studio.person("Asha Rao", None).await?;
    muted_studio
        .as_person(
            asha,
            Method::PUT,
            "/api/notifications/preferences",
            Some(&json!({
                "channel": "muted",
                "teams_channel": null,
                "quiet_hours": null,
                "utc_offset_minutes": 0,
            })),
        )
        .await?;
    let no_mail = studio_sending_mail(false).await?;
    let ravi = no_mail
        .person("Ravi Kumar", Some("ravi.kumar@example.org"))
        .await?;

    let muted = muted_studio
        .as_person(asha, Method::POST, "/api/notifications/test", None)
        .await?;
    let unsent = no_mail
        .as_person(ravi, Method::POST, "/api/notifications/test", None)
        .await?;
    let preferences = no_mail
        .as_person(ravi, Method::GET, "/api/notifications/preferences", None)
        .await?;

    assert_eq!(muted.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(muted.json()?["code"], "notifications_off");
    assert_eq!(unsent.status, StatusCode::CONFLICT);
    assert_eq!(unsent.json()?["code"], "email_not_set_up");
    assert_eq!(preferences.json()?["email_ready"], false);
    assert_eq!(no_mail.notifier.sent().len(), 0);
    Ok(())
}
