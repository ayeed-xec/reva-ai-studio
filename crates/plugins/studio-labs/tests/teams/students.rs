use axum::http::{Method, StatusCode};
use studio_auth::persona::Persona;
use uuid::Uuid;

use crate::support::{Host, TestResult, titles};

#[tokio::test]
async fn student_sees_only_labs_of_their_batches() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Persona::Admin, "Lab Admin").await?;
    let diya = host.sign_in(Persona::Student, "Diya Patel").await?;
    let (hers, other) = (Uuid::now_v7(), Uuid::now_v7());
    host.enrol(&diya, hers);
    let shared = host.create_lab(&admin, "G21").await?;
    let elsewhere = host.create_lab(&admin, "G22").await?;
    host.publish(&admin, (&shared, 1), hers, 0).await?;
    let foreign = host.publish(&admin, (&elsewhere, 1), other, 0).await?;

    let listed = host.send(&diya, Method::GET, "/assigned", None).await?;
    let peeked = host
        .send(
            &diya,
            Method::GET,
            &format!("/assigned/{}", foreign.text("id")),
            None,
        )
        .await?;

    assert_eq!(titles(&listed, "labs", "slug"), ["G21"]);
    assert_eq!(peeked.status, StatusCode::NOT_FOUND);
    Ok(())
}

#[tokio::test]
async fn student_in_two_batches_sees_both() -> TestResult {
    let host = Host::start().await?;
    let admin = host.sign_in(Persona::Admin, "Lab Admin").await?;
    let diya = host.sign_in(Persona::Student, "Diya Patel").await?;
    let (core, elective) = (Uuid::now_v7(), Uuid::now_v7());
    host.enrol(&diya, core);
    host.enrol(&diya, elective);
    let theory = host.create_lab(&admin, "G21").await?;
    let practice = host.create_lab(&admin, "E07").await?;
    host.publish(&admin, (&theory, 1), core, 0).await?;
    host.publish(&admin, (&practice, 1), elective, 0).await?;

    let listed = host.send(&diya, Method::GET, "/assigned", None).await?;

    let mut rows: Vec<(String, String)> = titles(&listed, "labs", "lab_id")
        .into_iter()
        .zip(titles(&listed, "labs", "cohort_id"))
        .collect();
    rows.sort();
    let mut expected = vec![(practice, elective.to_string()), (theory, core.to_string())];
    expected.sort();
    assert_eq!(rows, expected);
    Ok(())
}
