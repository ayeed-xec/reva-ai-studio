use studio_plugin::UserId;
use studio_plugin::events::{
    AttachedFile, Decision, DecisionKind, NotificationRequested, NotificationWithFiles,
};
use studio_ports::identity::EmailAddress;
use studio_ports::notifier::{NotifyError, Recipient};

use crate::support::{TestResult, studio};

fn approved(person: UserId) -> NotificationRequested {
    Decision {
        recipient: person,
        kind: DecisionKind::ReservationApproved,
        reference: "reservation-1".to_owned(),
        what: "GPU reservation for Monday 10:00".to_owned(),
        detail: "Arrive five minutes early.".to_owned(),
    }
    .notice()
}

#[tokio::test]
async fn every_decision_kind_has_a_template() -> TestResult {
    let studio = studio().await?;
    for kind in DecisionKind::ALL {
        let found: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM notifications_templates WHERE topic = $1)",
        )
        .bind(kind.topic())
        .fetch_one(studio.state.db.pool())
        .await?;
        assert!(found, "{} has no template", kind.topic());
    }
    Ok(())
}

#[tokio::test]
async fn a_decision_is_mailed_when_mail_is_set_up() -> TestResult {
    let studio = studio().await?;
    let person = studio
        .student(studio.batch, "r1", "Fixture Student", true)
        .await?
        .ok_or("no account")?;

    studio
        .state
        .publish(&approved(UserId::from_uuid(person.as_uuid())));
    let sent = studio.settle().await?;

    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].subject,
        "Approved: GPU reservation for Monday 10:00"
    );
    assert!(sent[0].body.contains("Arrive five minutes early."));
    assert_eq!(studio.inbox(person.as_uuid()).await?, Vec::<String>::new());
    Ok(())
}

#[tokio::test]
async fn without_mail_the_decision_is_kept_in_the_app() -> TestResult {
    let studio = studio().await?;
    let person = studio
        .student(studio.batch, "r2", "Fixture Student", true)
        .await?
        .ok_or("no account")?;
    studio
        .notifier
        .faults()
        .fail_every_call(NotifyError::UnsupportedRecipient(Recipient::Email(
            EmailAddress::new("r2@example.org")?,
        )));

    studio
        .state
        .publish(&approved(UserId::from_uuid(person.as_uuid())));
    let sent = studio.settle().await?;

    assert_eq!(sent, Vec::new());
    assert_eq!(
        studio.inbox(person.as_uuid()).await?,
        vec!["Approved: GPU reservation for Monday 10:00".to_owned()]
    );
    Ok(())
}

#[tokio::test]
async fn a_person_without_an_address_finds_the_decision_in_the_app() -> TestResult {
    let studio = studio().await?;
    let person = studio
        .student(studio.batch, "r3", "Fixture Student", true)
        .await?
        .ok_or("no account")?;
    sqlx::query("UPDATE users SET email = NULL WHERE id = $1")
        .bind(person.as_uuid())
        .execute(studio.state.db.pool())
        .await?;

    studio
        .state
        .publish(&approved(UserId::from_uuid(person.as_uuid())));
    let sent = studio.settle().await?;

    assert_eq!(sent, Vec::new());
    assert_eq!(
        studio.inbox(person.as_uuid()).await?,
        vec!["Approved: GPU reservation for Monday 10:00".to_owned()]
    );
    Ok(())
}

#[tokio::test]
async fn files_travel_with_the_mail() -> TestResult {
    let studio = studio().await?;
    let person = studio
        .student(studio.batch, "r4", "Fixture Student", true)
        .await?
        .ok_or("no account")?;
    let mut request = approved(UserId::from_uuid(person.as_uuid()));
    request.reference = "with-files".to_owned();

    studio.state.publish(&NotificationWithFiles {
        request,
        files: vec![AttachedFile {
            file_name: "weekly-report.pdf".to_owned(),
            content_type: "application/pdf".to_owned(),
            bytes: b"%PDF-1.5".to_vec(),
        }],
    });
    studio.settle().await?;

    let attached = studio.notifier.sent_with_attachments();
    assert_eq!(attached.len(), 1);
    assert_eq!(attached[0].1[0].file_name, "weekly-report.pdf");
    assert_eq!(attached[0].1[0].bytes, b"%PDF-1.5".to_vec());
    let kept: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications_deliveries WHERE attachments IS NOT NULL",
    )
    .fetch_one(studio.state.db.pool())
    .await?;
    assert_eq!(kept, 0);
    Ok(())
}

#[tokio::test]
async fn files_over_the_limit_are_left_off_and_the_message_still_goes() -> TestResult {
    let studio = studio().await?;
    let person = studio
        .student(studio.batch, "r5", "Fixture Student", true)
        .await?
        .ok_or("no account")?;
    let mut request = approved(UserId::from_uuid(person.as_uuid()));
    request.reference = "too-big".to_owned();

    studio.state.publish(&NotificationWithFiles {
        request,
        files: vec![AttachedFile {
            file_name: "huge.pdf".to_owned(),
            content_type: "application/pdf".to_owned(),
            bytes: vec![0; 10 * 1024 * 1024 + 1],
        }],
    });
    let sent = studio.settle().await?;

    assert_eq!(sent.len(), 1);
    assert_eq!(studio.notifier.sent_with_attachments().len(), 0);
    Ok(())
}
