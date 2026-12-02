use std::time::Duration;

use axum::http::{Method, StatusCode};
use studio_auth::persona::Persona;
use studio_plugin::events::teaching::LabPublished;
use uuid::Uuid;

use crate::support::{Host, Session, TestResult, titles};

struct Team {
    admin: Session,
    asha: Session,
    ravi: Session,
    lab: String,
    first: Uuid,
    second: Uuid,
}

async fn shared_lab(host: &Host) -> Result<Team, Box<dyn std::error::Error>> {
    let admin = host.sign_in(Persona::Admin, "Lab Admin").await?;
    let asha = host.sign_in(Persona::Faculty, "Asha Rao").await?;
    let ravi = host.sign_in(Persona::Faculty, "Ravi Kumar").await?;
    let (first, second) = (Uuid::now_v7(), Uuid::now_v7());
    let lab = host.create_lab(&admin, "G21").await?;
    host.add_to_team(&admin, &lab, &asha, "lead").await?;
    host.add_to_team(&admin, &lab, &ravi, "teacher").await?;
    host.teach_batch(&admin, &asha, first).await?;
    host.teach_batch(&admin, &ravi, second).await?;
    Ok(Team {
        admin,
        asha,
        ravi,
        lab,
        first,
        second,
    })
}

async fn announced(host: &Host, count: usize) -> Vec<LabPublished> {
    for _ in 0..250 {
        let seen = host.announcements();
        if seen.len() >= count {
            return seen;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    host.announcements()
}

#[tokio::test]
async fn each_teacher_publishes_to_their_own_batch_with_their_own_dates() -> TestResult {
    let host = Host::start().await?;
    let team = shared_lab(&host).await?;

    let by_lead = host
        .publish(&team.asha, (&team.lab, 1), team.first, 0)
        .await?;
    let by_teacher = host
        .publish(&team.ravi, (&team.lab, 1), team.second, 2)
        .await?;
    let detail = host
        .send(
            &team.asha,
            Method::GET,
            &format!("/labs/{}", team.lab),
            None,
        )
        .await?;

    assert_eq!(by_lead.status, StatusCode::CREATED, "{}", by_lead.body);
    assert_eq!(
        by_teacher.status,
        StatusCode::CREATED,
        "{}",
        by_teacher.body
    );
    let batches = titles(&detail, "assignments", "cohort_id");
    assert_eq!(batches, [team.second.to_string(), team.first.to_string()]);
    assert_eq!(
        titles(&detail, "assignments", "opens_at"),
        [host.at(2)?, host.at(0)?]
    );
    let mut announced = announced(&host, 2).await;
    announced.sort_by_key(|published| published.opens_at);
    let who: Vec<(Uuid, Uuid)> = announced
        .iter()
        .map(|published| (published.batch, published.published_by.as_uuid()))
        .collect();
    assert_eq!(
        who,
        [(team.first, team.asha.id), (team.second, team.ravi.id)]
    );
    let first = &announced[0];
    assert_eq!(first.assignment.to_string(), by_lead.text("id"));
    assert_eq!(first.lab.to_string(), team.lab);
    assert_eq!(first.version, 1);
    assert_eq!(first.title, "Lab G21");
    assert_eq!(
        first.checks_key,
        format!("labs/{}/v1/checks.py", team.lab.replace('-', ""))
    );
    assert_eq!(first.due_at - first.opens_at, time::Duration::days(7));
    Ok(())
}

#[tokio::test]
async fn teacher_cannot_publish_to_a_batch_they_do_not_teach() -> TestResult {
    let host = Host::start().await?;
    let team = shared_lab(&host).await?;

    let refused = host
        .publish(&team.ravi, (&team.lab, 1), team.first, 0)
        .await?;

    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
    assert_eq!(refused.body["code"], "not_batch_teacher");
    assert_eq!(
        refused.text("message"),
        "You do not teach this batch. Ask the AI Lab administrators to add you."
    );
    Ok(())
}

#[tokio::test]
async fn a_batch_teacher_outside_the_lab_team_cannot_publish_it() -> TestResult {
    let host = Host::start().await?;
    let team = shared_lab(&host).await?;
    let meena = host.sign_in(Persona::Faculty, "Meena Iyer").await?;
    let third = Uuid::now_v7();
    host.teach_batch(&team.admin, &meena, third).await?;

    let refused = host.publish(&meena, (&team.lab, 1), third, 0).await?;

    assert_eq!(refused.status, StatusCode::NOT_FOUND, "{}", refused.body);
    assert_eq!(refused.body["code"], "lab_not_found");
    Ok(())
}

#[tokio::test]
async fn the_leads_new_version_leaves_a_running_batch_on_its_version() -> TestResult {
    let host = Host::start().await?;
    let team = shared_lab(&host).await?;
    let (early, late) = (
        host.sign_in(Persona::Student, "Diya Patel").await?,
        host.sign_in(Persona::Student, "Kiran Shetty").await?,
    );
    host.enrol(&early, team.first);
    host.enrol(&late, team.second);
    host.publish(&team.asha, (&team.lab, 1), team.first, 0)
        .await?;

    let started = host
        .send(
            &team.asha,
            Method::POST,
            &format!("/labs/{}/versions", team.lab),
            None,
        )
        .await?;
    host.upload(
        &team.asha,
        &format!("/labs/{}/versions/2/files/notebook.ipynb", team.lab),
        b"second edition",
    )
    .await?;
    let second = host
        .publish(&team.ravi, (&team.lab, 2), team.second, 0)
        .await?;
    let early_labs = host.send(&early, Method::GET, "/assigned", None).await?;
    let late_labs = host.send(&late, Method::GET, "/assigned", None).await?;

    assert_eq!(started.status, StatusCode::CREATED, "{}", started.body);
    assert_eq!(second.status, StatusCode::CREATED, "{}", second.body);
    assert_eq!(early_labs.body["labs"][0]["version"], 1);
    assert_eq!(late_labs.body["labs"][0]["version"], 2);
    Ok(())
}

#[tokio::test]
async fn admin_publishes_for_any_batch() -> TestResult {
    let host = Host::start().await?;
    let team = shared_lab(&host).await?;
    let unstaffed = Uuid::now_v7();

    let published = host
        .publish(&team.admin, (&team.lab, 1), unstaffed, 0)
        .await?;

    assert_eq!(published.status, StatusCode::CREATED, "{}", published.body);
    Ok(())
}

#[tokio::test]
async fn a_lab_is_published_again_to_next_semesters_batch() -> TestResult {
    let host = Host::start().await?;
    let team = shared_lab(&host).await?;
    let next_semester = Uuid::now_v7();
    host.teach_batch(&team.admin, &team.asha, next_semester)
        .await?;
    host.publish(&team.asha, (&team.lab, 1), team.first, 0)
        .await?;

    let reused = host
        .publish(&team.asha, (&team.lab, 1), next_semester, 120)
        .await?;
    let twice = host
        .publish(&team.asha, (&team.lab, 1), team.first, 0)
        .await?;

    assert_eq!(reused.status, StatusCode::CREATED, "{}", reused.body);
    assert_eq!(twice.status, StatusCode::CONFLICT);
    assert_eq!(twice.body["code"], "already_assigned");
    Ok(())
}
