use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::persona::Persona;
use studio_labs::LabStandings;
use studio_plugin::Clock;
use studio_ports::labs::LabAccess;
use studio_ports::live_class::{LiveClassError, ModelUse, WorkState};
use studio_ports::roster::{BatchId, PersonId, RosterEntry};
use time::Duration;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::support::{Host, Session, TestResult, titles};

struct Room {
    admin: Session,
    asha: Session,
    ravi: Session,
    batch: Uuid,
    session: String,
}

async fn running_class(host: &Host) -> Result<Room, Box<dyn std::error::Error>> {
    let admin = host.sign_in(Persona::Admin, "Lab Admin").await?;
    let asha = host.sign_in(Persona::Faculty, "Asha Rao").await?;
    let ravi = host.sign_in(Persona::Faculty, "Ravi Kumar").await?;
    let batch = Uuid::now_v7();
    host.teach_batch(&admin, &asha, batch).await?;
    let created = host
        .send(
            &asha,
            Method::POST,
            "/class-slots",
            Some(json!({
                "cohort_id": batch,
                "name": "Y3 Batch 1, Thursday lab",
                "starts_at": (host.clock.now() - Duration::minutes(30)).format(&Rfc3339)?,
                "ends_at": (host.clock.now() + Duration::minutes(90)).format(&Rfc3339)?,
            })),
        )
        .await?;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    Ok(Room {
        admin,
        asha,
        ravi,
        batch,
        session: created.text("id"),
    })
}

async fn student(
    host: &Host,
    room: &Room,
    name: &str,
    state: WorkState,
    requests: u32,
    here: bool,
) -> Result<Session, Box<dyn std::error::Error>> {
    let learner = host.sign_in(Persona::Student, name).await?;
    host.roster.enrol(
        BatchId::from_uuid(room.batch),
        RosterEntry {
            roll_number: format!("R{}", learner.id.simple()),
            display_name: name.to_owned(),
            email: format!("{}@example.edu", learner.id.simple()),
            person: Some(PersonId::from_uuid(learner.id)),
        },
    );
    let person = PersonId::from_uuid(learner.id);
    host.work.stand(person, state, 1, 2);
    host.model.record(person, requests, here);
    Ok(learner)
}

#[tokio::test]
async fn the_teacher_sees_who_is_in_and_how_each_student_is_doing() -> TestResult {
    let host = Host::start().await?;
    let room = running_class(&host).await?;
    student(&host, &room, "Diya Patel", WorkState::Done, 6, true).await?;
    student(&host, &room, "Kabir Shah", WorkState::Stuck, 11, true).await?;
    student(&host, &room, "Meera Nair", WorkState::Working, 0, false).await?;
    host.roster.enrol(
        BatchId::from_uuid(room.batch),
        RosterEntry {
            roll_number: "R999".to_owned(),
            display_name: "Not Yet".to_owned(),
            email: "not.yet@example.edu".to_owned(),
            person: None,
        },
    );
    host.model.wait(3);

    let live = host
        .send(
            &room.asha,
            Method::GET,
            &format!("/class-slots/{}/live", room.session),
            None,
        )
        .await?;

    assert_eq!(live.status, StatusCode::OK, "{}", live.body);
    assert_eq!(live.body["running"], true);
    assert_eq!(live.body["on_class_list"], 4);
    assert_eq!(live.body["here_now"], 2);
    assert_eq!(live.body["done"], 1);
    assert_eq!(live.body["working"], 1);
    assert_eq!(live.body["stuck"], 1);
    assert_eq!(live.body["not_signed_in"], 1);
    assert_eq!(live.body["waiting_for_model"], 3);
    assert_eq!(
        titles(&live, "students", "name"),
        ["Kabir Shah", "Meera Nair", "Diya Patel", "Not Yet"]
    );
    assert_eq!(live.body["students"][0]["model_requests"], 11);
    assert_eq!(live.body["students"][0]["progress"], "stuck");
    assert_eq!(live.body["students"][3]["progress"], "not_signed_in");
    Ok(())
}

#[tokio::test]
async fn an_administrator_can_watch_any_class() -> TestResult {
    let host = Host::start().await?;
    let room = running_class(&host).await?;

    let live = host
        .send(
            &room.admin,
            Method::GET,
            &format!("/class-slots/{}/live", room.session),
            None,
        )
        .await?;

    assert_eq!(live.status, StatusCode::OK, "{}", live.body);
    Ok(())
}

#[tokio::test]
async fn a_teacher_of_another_batch_cannot_watch_or_change_the_class() -> TestResult {
    let host = Host::start().await?;
    let room = running_class(&host).await?;
    host.teach_batch(&room.admin, &room.ravi, Uuid::now_v7())
        .await?;
    let uri = format!("/class-slots/{}", room.session);

    let live = host
        .send(&room.ravi, Method::GET, &format!("{uri}/live"), None)
        .await?;
    let change = host
        .send(
            &room.ravi,
            Method::PUT,
            &format!("{uri}/answer-length"),
            Some(json!({ "answer_tokens": 512 })),
        )
        .await?;

    assert_eq!(live.status, StatusCode::FORBIDDEN, "{}", live.body);
    assert_eq!(live.body["code"], "not_batch_teacher");
    assert_eq!(change.status, StatusCode::FORBIDDEN, "{}", change.body);
    let now = host.clock.now();
    let unchanged = host
        .model
        .usage(&[], Uuid::parse_str(&room.session)?, now, now)
        .await?;
    assert_eq!(unchanged.class_answer_tokens, None);
    Ok(())
}

#[tokio::test]
async fn the_teacher_gives_the_class_longer_answers_and_takes_it_back() -> TestResult {
    let host = Host::start().await?;
    let room = running_class(&host).await?;
    let uri = format!("/class-slots/{}", room.session);

    let raised = host
        .send(
            &room.asha,
            Method::PUT,
            &format!("{uri}/answer-length"),
            Some(json!({ "answer_tokens": 512 })),
        )
        .await?;
    let after_raising = host
        .send(&room.asha, Method::GET, &format!("{uri}/live"), None)
        .await?;
    let restored = host
        .send(
            &room.asha,
            Method::DELETE,
            &format!("{uri}/answer-length"),
            None,
        )
        .await?;
    let after_restoring = host
        .send(&room.asha, Method::GET, &format!("{uri}/live"), None)
        .await?;

    assert_eq!(raised.status, StatusCode::NO_CONTENT, "{}", raised.body);
    assert_eq!(after_raising.body["answer_length"]["current_tokens"], 512);
    assert_eq!(after_raising.body["answer_length"]["class_tokens"], 512);
    assert_eq!(restored.status, StatusCode::NO_CONTENT, "{}", restored.body);
    assert_eq!(after_restoring.body["answer_length"]["current_tokens"], 1);
    assert_eq!(
        after_restoring.body["answer_length"]["class_tokens"],
        serde_json::Value::Null
    );
    Ok(())
}

#[tokio::test]
async fn unreadable_figures_ask_the_teacher_to_try_again() -> TestResult {
    let host = Host::start().await?;
    let room = running_class(&host).await?;
    host.model
        .faults()
        .fail_every_call(LiveClassError::Unavailable("down".to_owned()));

    let live = host
        .send(
            &room.asha,
            Method::GET,
            &format!("/class-slots/{}/live", room.session),
            None,
        )
        .await?;

    assert_eq!(live.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(live.body["code"], "class_figures_unavailable");
    Ok(())
}

#[tokio::test]
async fn an_unknown_class_session_is_not_found() -> TestResult {
    let host = Host::start().await?;
    let room = running_class(&host).await?;

    let live = host
        .send(
            &room.asha,
            Method::GET,
            &format!("/class-slots/{}/live", Uuid::now_v7()),
            None,
        )
        .await?;

    assert_eq!(live.status, StatusCode::NOT_FOUND);
    assert_eq!(live.body["code"], "class_slot_not_found");
    Ok(())
}

#[tokio::test]
async fn a_student_is_told_which_class_session_is_running_for_their_batch() -> TestResult {
    let host = Host::start().await?;
    let room = running_class(&host).await?;
    let diya = student(&host, &room, "Diya Patel", WorkState::Working, 0, true).await?;
    let standings = LabStandings::new(host.pool().clone(), host.roster.clone());
    let person = PersonId::from_uuid(diya.id);

    let during = standings.standing("g21", person, host.clock.now()).await?;
    let after = standings
        .standing("g21", person, host.clock.now() + Duration::hours(3))
        .await?;

    assert_eq!(
        during.class_session.map(|session| session.to_string()),
        Some(room.session)
    );
    assert_eq!(after.class_session, None);
    Ok(())
}
