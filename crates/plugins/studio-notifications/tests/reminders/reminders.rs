use studio_ports::notifier::Recipient;
use time::Duration;
use uuid::Uuid;

use crate::support::{TestResult, studio, subjects};

#[tokio::test]
async fn every_student_with_an_account_gets_the_new_lab_once() -> TestResult {
    let studio = studio().await?;
    studio
        .student(studio.batch, "21001", "Asha Rao", true)
        .await?;
    studio
        .student(studio.batch, "21002", "Ben Dsouza", true)
        .await?;
    studio
        .student(studio.batch, "21003", "Chitra Iyer", false)
        .await?;
    let assignment = studio.publish_lab(studio.batch, Duration::days(3));

    let sent = studio.settle().await?;
    assert_eq!(subjects(&sent), ["New lab: Intro to NumPy"; 2]);
    assert_eq!(
        sent[0].body,
        "A new lab, Intro to NumPy, is open for your class and is due 2026-12-04 09:00 UTC."
    );

    studio.publish_lab_again(assignment, studio.batch, Duration::days(3));
    assert_eq!(studio.settle().await?.len(), 2);
    Ok(())
}

#[tokio::test]
async fn recipients_are_the_class_list_of_the_published_batch() -> TestResult {
    let studio = studio().await?;
    let other_batch = Uuid::now_v7();
    studio
        .student(studio.batch, "21001", "Asha Rao", true)
        .await?;
    studio
        .student(other_batch, "22001", "Dev Menon", true)
        .await?;
    studio.publish_lab(studio.batch, Duration::days(3));

    let sent = studio.settle().await?;
    assert_eq!(sent.len(), 1);
    assert!(matches!(
        &sent[0].recipient,
        Recipient::Email(address) if address.as_str() == "21001@example.org"
    ));
    Ok(())
}

#[tokio::test]
async fn due_in_24_hours_goes_out_once_when_the_window_opens() -> TestResult {
    let studio = studio().await?;
    studio
        .student(studio.batch, "21001", "Asha Rao", true)
        .await?;
    let assignment = studio.publish_lab(studio.batch, Duration::days(3));
    assert_eq!(studio.settle().await?.len(), 1);

    studio.clock.advance(Duration::hours(47));
    assert_eq!(studio.settle().await?.len(), 1);

    studio.clock.advance(Duration::hours(2));
    let sent = studio.settle().await?;
    assert_eq!(
        subjects(&sent),
        ["Due in 24 hours: Intro to NumPy", "New lab: Intro to NumPy"]
    );

    studio.publish_lab_again(assignment, studio.batch, Duration::days(3));
    studio.clock.advance(Duration::hours(30));
    assert_eq!(studio.settle().await?.len(), 2);
    Ok(())
}

#[tokio::test]
async fn a_lab_due_within_a_day_is_reminded_at_once_and_a_past_due_one_never() -> TestResult {
    let studio = studio().await?;
    studio
        .student(studio.batch, "21001", "Asha Rao", true)
        .await?;
    studio.publish_lab(studio.batch, Duration::hours(5));
    assert_eq!(
        subjects(&studio.settle().await?),
        ["Due in 24 hours: Intro to NumPy", "New lab: Intro to NumPy"]
    );

    studio.publish_lab(studio.batch, Duration::hours(-1));
    let sent = studio.settle().await?;
    assert_eq!(sent.len(), 3);
    Ok(())
}

#[tokio::test]
async fn a_changed_due_date_moves_the_reminder() -> TestResult {
    let studio = studio().await?;
    studio
        .student(studio.batch, "21001", "Asha Rao", true)
        .await?;
    let assignment = studio.publish_lab(studio.batch, Duration::days(2));
    assert_eq!(studio.settle().await?.len(), 1);
    studio.publish_lab_again(assignment, studio.batch, Duration::days(5));
    assert_eq!(studio.settle().await?.len(), 1);

    studio.clock.advance(Duration::hours(30));
    assert_eq!(studio.settle().await?.len(), 1);

    studio.clock.advance(Duration::days(3));
    assert_eq!(studio.settle().await?.len(), 2);
    Ok(())
}

#[tokio::test]
async fn grades_released_reaches_each_student_once() -> TestResult {
    let studio = studio().await?;
    studio
        .student(studio.batch, "21001", "Asha Rao", true)
        .await?;
    studio
        .student(studio.batch, "21002", "Ben Dsouza", true)
        .await?;
    let assignment = studio.publish_lab(studio.batch, Duration::days(30));
    assert_eq!(studio.settle().await?.len(), 2);

    studio.release_grades(assignment, studio.batch);
    studio.release_grades(assignment, studio.batch);
    let sent = studio.settle().await?;
    let released: Vec<_> = sent
        .iter()
        .filter(|notification| notification.subject == "Grades released: Intro to NumPy")
        .collect();
    assert_eq!(released.len(), 2);
    assert_eq!(
        released[0].body,
        "Grades for the lab Intro to NumPy were released to your class on 2026-12-01 09:00 UTC."
    );
    Ok(())
}
