use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_booking::domain::names::{BookingId, Minutes, Pool};
use studio_booking::domain::slice::BOOKING_LABEL;
use studio_booking::{BOOK_CARD, BOOK_LAB_CARD, Booking, MANAGE};
use studio_booking::{cards, service};
use studio_compute::cards::LayoutRun;
use studio_compute::fakes::CardCall;
use studio_compute::labels::Labels;
use studio_compute::names::{LabelKey, LabelValue, Namespace, WorkloadName};
use studio_compute::provider::ComputeProvider;
use studio_compute::workload::{Workload, WorkloadKind, WorkloadPhase, WorkloadSpec};
use studio_plugin::{Caller, Plugin, UserId};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::support::{SESSIONS, Studio, TestResult, at, on};

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

fn booker(user: UserId) -> Caller {
    Caller::new(user, [BOOK_CARD])
}

fn mentor(user: UserId) -> Caller {
    Caller::new(user, [BOOK_CARD, BOOK_LAB_CARD])
}

fn stamp(moment: OffsetDateTime) -> Outcome<String> {
    Ok(moment.format(&Rfc3339)?)
}

async fn book(
    studio: &Studio,
    user: UserId,
    size_gb: u16,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Outcome<(StatusCode, Value)> {
    studio
        .send(
            &booker(user),
            Method::POST,
            "/cards/holds",
            Some(json!({ "size_gb": size_gb, "starts_at": stamp(from)?, "ends_at": stamp(to)? })),
        )
        .await
}

async fn lab(
    studio: &Studio,
    user: UserId,
    students: u32,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Outcome<(StatusCode, Value)> {
    studio
        .send(
            &mentor(user),
            Method::POST,
            "/cards/labs",
            Some(json!({ "students": students, "starts_at": stamp(from)?, "ends_at": stamp(to)? })),
        )
        .await
}

async fn menu(
    studio: &Studio,
    user: UserId,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Outcome<Vec<Value>> {
    let path = format!(
        "/cards/menu?starts_at={}&ends_at={}",
        stamp(from)?.replace('+', "%2B"),
        stamp(to)?.replace('+', "%2B")
    );
    let (status, body) = studio.send(&booker(user), Method::GET, &path, None).await?;
    assert_eq!(status, StatusCode::OK, "{body}");
    Ok(body["sizes"].as_array().cloned().unwrap_or_default())
}

async fn tend(studio: &Studio) -> TestResult {
    cards::tend(&studio.desk(), studio.pool(), studio.now()).await?;
    Ok(())
}

async fn sessions(studio: &Studio) -> Outcome<Vec<Workload>> {
    Ok(studio
        .compute
        .list_workloads(&Namespace::new(SESSIONS)?, &Labels::new())
        .await?)
}

async fn card_state(studio: &Studio, card: &str) -> Outcome<String> {
    Ok(
        sqlx::query_scalar("SELECT state::text FROM booking_cards WHERE id = $1")
            .bind(card)
            .fetch_one(studio.pool())
            .await?,
    )
}

fn scaled(calls: &[CardCall], engine: &str) -> Vec<u32> {
    calls
        .iter()
        .filter_map(|call| match call {
            CardCall::Scale {
                engine: scaled,
                replicas,
            } if scaled == engine => Some(*replicas),
            _ => None,
        })
        .collect()
}

fn layouts(calls: &[CardCall]) -> Vec<String> {
    calls
        .iter()
        .filter_map(|call| match call {
            CardCall::Layout { layout, .. } => Some(layout.clone()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn card_a_is_never_lent_even_when_every_other_card_is_taken() -> TestResult {
    let studio = Studio::with_cards().await?;
    let mut lent = Vec::new();
    for name in ["Asha", "Bala", "Chitra"] {
        let user = studio.person(name, Pool::Researcher).await?;
        let (status, body) = book(&studio, user, 96, at(10, 0), at(12, 0)).await?;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        lent.push(body["card"].clone());
    }
    assert_eq!(lent, vec![json!("D"), json!("C"), json!("B")]);

    let late = studio.person("Dev", Pool::Researcher).await?;
    let (status, body) = book(&studio, late, 96, at(10, 0), at(12, 0)).await?;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "size_unavailable");

    studio.move_to(at(9, 30));
    tend(&studio).await?;
    let calls = studio.card_ops()?.calls();
    assert_eq!(scaled(&calls, "student-llm"), [] as [u32; 0]);
    assert_eq!(scaled(&calls, "student-llm4"), vec![0]);
    assert_eq!(card_state(&studio, "A").await?, "serving");
    Ok(())
}

#[tokio::test]
async fn a_busy_card_is_drained_but_never_resliced_until_it_is_idle() -> TestResult {
    let studio = Studio::with_cards().await?;
    let user = studio.person("Asha", Pool::Researcher).await?;
    let (status, body) = book(&studio, user, 48, at(10, 0), at(12, 0)).await?;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["card"], "D");

    tend(&studio).await?;
    assert_eq!(card_state(&studio, "D").await?, "serving");

    studio.move_to(at(9, 30));
    tend(&studio).await?;
    assert_eq!(card_state(&studio, "D").await?, "draining");
    tend(&studio).await?;
    assert_eq!(card_state(&studio, "D").await?, "draining");
    assert_eq!(layouts(&studio.card_ops()?.calls()), [] as [String; 0]);

    studio.card_ops()?.set_engine_pods("student-llm4", 0);
    tend(&studio).await?;
    assert_eq!(card_state(&studio, "D").await?, "reslicing");
    assert_eq!(
        layouts(&studio.card_ops()?.calls()),
        vec!["0 4g.96gb\n1 2g.48gb,2g.48gb\n".to_owned()]
    );
    Ok(())
}

#[tokio::test]
async fn a_booking_needs_thirty_minutes_lead_and_is_offered_the_next_feasible_slot() -> TestResult {
    let studio = Studio::with_cards().await?;
    let user = studio.person("Asha", Pool::Researcher).await?;

    let (status, body) = book(&studio, user, 48, at(9, 15), at(10, 15)).await?;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    for size in menu(&studio, user, at(9, 15), at(10, 15)).await? {
        assert_eq!(size["greyed"], true);
        assert_eq!(size["answer"], "next_slot");
        assert_eq!(size["starts_at"], stamp(at(9, 45))?);
    }

    for name in ["Bala", "Chitra", "Dev"] {
        let other = studio.person(name, Pool::Researcher).await?;
        let (status, body) = book(&studio, other, 96, at(10, 0), at(12, 0)).await?;
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }
    let sizes = menu(&studio, user, at(10, 0), at(12, 0)).await?;
    assert_eq!(sizes[2]["size_gb"], 96);
    assert_eq!(sizes[2]["starts_at"], stamp(at(12, 0))?);
    assert_eq!(sizes[1]["size_gb"], 48);
    assert_eq!(sizes[1]["starts_at"], stamp(at(12, 30))?);
    Ok(())
}

#[tokio::test]
async fn sizes_that_cannot_be_honoured_are_greyed_out() -> TestResult {
    let studio = Studio::with_cards().await?;
    let asha = studio.person("Asha", Pool::Researcher).await?;
    let (_, body) = book(&studio, asha, 48, at(10, 0), at(12, 0)).await?;
    assert_eq!(body["card"], "D");
    for name in ["Bala", "Chitra"] {
        let other = studio.person(name, Pool::Researcher).await?;
        book(&studio, other, 96, at(10, 0), at(12, 0)).await?;
    }

    let greyed: Vec<(Value, Value)> = menu(&studio, asha, at(10, 0), at(12, 0))
        .await?
        .iter()
        .map(|size| (size["size_gb"].clone(), size["greyed"].clone()))
        .collect();
    assert_eq!(
        greyed,
        vec![
            (json!(24), json!(true)),
            (json!(48), json!(false)),
            (json!(96), json!(true)),
        ]
    );
    let (status, body) = book(&studio, asha, 12, at(10, 0), at(12, 0)).await?;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    Ok(())
}

#[tokio::test]
async fn a_returned_card_is_restored_to_whole_inference() -> TestResult {
    let studio = Studio::with_cards().await?;
    let ops = studio.card_ops()?;
    ops.finish_layouts_as(Some(LayoutRun::Succeeded));
    ops.set_engine_pods("student-llm4", 0);
    let asha = studio.person("Asha", Pool::Researcher).await?;
    let (_, body) = book(&studio, asha, 48, at(10, 0), at(11, 0)).await?;
    let id = body["id"]
        .as_str()
        .ok_or("the booking has an id")?
        .to_owned();

    studio.move_to(at(9, 30));
    for _ in 0..3 {
        tend(&studio).await?;
    }
    assert_eq!(card_state(&studio, "D").await?, "lent");

    studio.move_to(at(10, 0));
    tend(&studio).await?;
    let started = sessions(&studio).await?;
    assert_eq!(started.len(), 1);
    assert_eq!(
        started[0]
            .spec
            .gpu
            .as_ref()
            .map(|gpu| gpu.resource.as_str().to_owned()),
        Some("nvidia.com/mig-2g.48gb".to_owned())
    );

    studio.move_to(at(10, 20));
    let (status, body) = studio
        .send(
            &booker(asha),
            Method::POST,
            &format!("/cards/holds/{id}/release"),
            None,
        )
        .await?;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    tend(&studio).await?;
    assert_eq!(sessions(&studio).await?.len(), 0);
    tend(&studio).await?;
    assert_eq!(card_state(&studio, "D").await?, "restoring");
    tend(&studio).await?;
    assert_eq!(card_state(&studio, "D").await?, "serving");

    let calls = ops.calls();
    assert_eq!(scaled(&calls, "student-llm4"), vec![0, 1]);
    assert_eq!(
        layouts(&calls).last().map(String::as_str),
        Some("0 4g.96gb\n1 4g.96gb\n")
    );
    let restarts = calls
        .iter()
        .filter(|call| matches!(call, CardCall::RestartExporter { node } if node == "worker-1"))
        .count();
    assert_eq!(restarts, 2);
    Ok(())
}

#[tokio::test]
async fn two_researchers_asking_for_overlapping_sizes_get_cards_that_fit_both() -> TestResult {
    let studio = Studio::with_cards().await?;
    let asha = studio.person("Asha", Pool::Researcher).await?;
    let bala = studio.person("Bala", Pool::Researcher).await?;
    let chitra = studio.person("Chitra", Pool::Researcher).await?;

    let (_, first) = book(&studio, asha, 48, at(10, 0), at(12, 0)).await?;
    let (_, second) = book(&studio, bala, 24, at(11, 0), at(13, 0)).await?;
    let (_, third) = book(&studio, chitra, 48, at(10, 0), at(12, 0)).await?;
    assert_eq!(first["card"], "D");
    assert_eq!(second["card"], "C");
    assert_eq!(third["card"], "D");

    let dev = studio.person("Dev", Pool::Researcher).await?;
    let esha = studio.person("Esha", Pool::Researcher).await?;
    let (left, right) = tokio::join!(
        book(&studio, dev, 96, at(14, 0), at(15, 0)),
        book(&studio, esha, 96, at(14, 0), at(15, 0)),
    );
    let (left, right) = (left?, right?);
    assert_eq!(left.0, StatusCode::CREATED, "{}", left.1);
    assert_eq!(right.0, StatusCode::CREATED, "{}", right.1);
    assert_ne!(left.1["card"], right.1["card"]);
    assert_ne!(left.1["card"], "B");
    assert_ne!(right.1["card"], "B");
    Ok(())
}

#[tokio::test]
async fn a_mentors_lab_takes_card_b_sized_by_the_class() -> TestResult {
    let studio = Studio::with_cards().await?;
    let teacher = studio.person("Mentor", Pool::Researcher).await?;

    let (status, body) = lab(&studio, teacher, 30, at(14, 0), at(17, 0)).await?;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["card"], "B");
    assert_eq!(body["size_gb"], 48);

    let (status, body) = lab(&studio, teacher, 10, at(10, 0), at(12, 0)).await?;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    let permission = Booking::new(studio.desk())
        .routes()
        .into_iter()
        .find(|route| route.path() == "/cards/labs")
        .map(|route| route.permission());
    assert_eq!(permission, Some(BOOK_LAB_CARD));

    let (status, body) = studio
        .send(&Caller::new(teacher, [MANAGE]), Method::GET, "/cards", None)
        .await?;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body.as_array().map(Vec::len), Some(4));
    Ok(())
}

async fn lend_d_for_an_hour(studio: &Studio, user: UserId) -> Outcome<BookingId> {
    let ops = studio.card_ops()?;
    ops.finish_layouts_as(Some(LayoutRun::Succeeded));
    ops.set_engine_pods("student-llm4", 0);
    let (status, body) = book(studio, user, 96, at(10, 0), at(11, 0)).await?;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["card"], "D");
    let id = BookingId::from_uuid(Uuid::parse_str(
        body["id"].as_str().ok_or("the booking has an id")?,
    )?);
    studio.move_to(at(9, 30));
    for _ in 0..3 {
        tend(studio).await?;
    }
    studio.move_to(at(10, 0));
    tend(studio).await?;
    assert_eq!(card_state(studio, "D").await?, "lent");
    assert_eq!(sessions(studio).await?.len(), 1);
    Ok(id)
}

async fn start_fine_tune(studio: &Studio, hold: BookingId) -> Outcome<WorkloadName> {
    let session = sessions(studio)
        .await?
        .into_iter()
        .next()
        .ok_or("the hold has a session")?;
    service::close_session(
        studio.pool(),
        studio.compute.as_ref(),
        &studio.settings.sessions,
        hold,
        studio.now(),
    )
    .await?;
    let name = WorkloadName::new("finetune-run-1")?;
    let labels = Labels::new().with(
        LabelKey::new(BOOKING_LABEL)?,
        LabelValue::new(hold.as_uuid().to_string())?,
    );
    studio
        .compute
        .create_workload(&WorkloadSpec {
            name: name.clone(),
            kind: WorkloadKind::BatchJob,
            labels,
            ..session.spec
        })
        .await?;
    Ok(name)
}

#[tokio::test]
async fn a_hold_closed_for_a_fine_tune_keeps_the_card_until_the_job_ends() -> TestResult {
    let studio = Studio::with_cards().await?;
    let asha = studio.person("Asha", Pool::Researcher).await?;
    let hold = lend_d_for_an_hour(&studio, asha).await?;
    let job = start_fine_tune(&studio, hold).await?;

    studio.move_to(at(10, 30));
    for _ in 0..3 {
        tend(&studio).await?;
    }
    let left: Vec<WorkloadKind> = sessions(&studio)
        .await?
        .iter()
        .map(|workload| workload.spec.kind)
        .collect();
    assert_eq!(left, vec![WorkloadKind::BatchJob]);
    assert_eq!(
        cards::mine(studio.pool(), asha, studio.now()).await?.len(),
        1
    );
    assert_eq!(card_state(&studio, "D").await?, "lent");

    studio.move_to(at(11, 1));
    for _ in 0..3 {
        tend(&studio).await?;
    }
    assert_eq!(
        cards::mine(studio.pool(), asha, studio.now()).await?.len(),
        0
    );
    assert_eq!(card_state(&studio, "D").await?, "lent");
    assert_eq!(sessions(&studio).await?.len(), 1);
    assert_eq!(scaled(&studio.card_ops()?.calls(), "student-llm4"), vec![0]);

    studio
        .compute
        .set_phase(&Namespace::new(SESSIONS)?, &job, WorkloadPhase::Succeeded);
    for _ in 0..3 {
        tend(&studio).await?;
    }
    assert_eq!(card_state(&studio, "D").await?, "serving");
    assert_eq!(
        scaled(&studio.card_ops()?.calls(), "student-llm4"),
        vec![0, 1]
    );
    Ok(())
}

#[tokio::test]
async fn a_hold_whose_session_ends_without_a_fine_tune_still_returns_the_card() -> TestResult {
    let studio = Studio::with_cards().await?;
    let asha = studio.person("Asha", Pool::Researcher).await?;
    lend_d_for_an_hour(&studio, asha).await?;
    let session = sessions(&studio)
        .await?
        .into_iter()
        .next()
        .ok_or("the hold has a session")?;
    studio.compute.set_phase(
        &Namespace::new(SESSIONS)?,
        &session.spec.name,
        WorkloadPhase::Succeeded,
    );
    for _ in 0..3 {
        tend(&studio).await?;
    }
    assert_eq!(
        cards::mine(studio.pool(), asha, studio.now()).await?.len(),
        0
    );
    assert_eq!(card_state(&studio, "D").await?, "serving");
    Ok(())
}

#[tokio::test]
async fn a_card_booking_needs_gpu_time_and_a_sane_range() -> TestResult {
    let studio = Studio::with_cards().await?;
    let poor = studio
        .person_with_hours("Esha", Pool::Researcher, Minutes::new(59))
        .await?;
    let (status, body) = book(&studio, poor, 48, at(12, 0), at(13, 0)).await?;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "not_enough_hours");

    let user = studio.person("Farah", Pool::Researcher).await?;
    for (from, to) in [
        (at(13, 0), at(12, 0)),
        (at(8, 0), at(9, 0)),
        (on(20, 12, 0), on(20, 13, 0)),
    ] {
        let (status, body) = book(&studio, user, 48, from, to).await?;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(body["code"], "slot_not_bookable");
    }
    let (status, body) = book(&studio, user, 48, at(12, 0), at(13, 0)).await?;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    Ok(())
}

#[tokio::test]
async fn lending_a_card_stops_the_engine_that_is_really_on_it() -> TestResult {
    let studio = Studio::with_cards().await?;
    studio.engines_on(&[
        ("worker-1", 0, "student-llm4"),
        ("worker-1", 1, "student-llm3"),
    ])?;
    let ops = studio.card_ops()?;
    ops.finish_layouts_as(Some(LayoutRun::Succeeded));
    let asha = studio.person("Asha", Pool::Researcher).await?;
    let (_, body) = book(&studio, asha, 48, at(10, 0), at(11, 0)).await?;
    assert_eq!(body["card"], "D");

    studio.move_to(at(9, 30));
    tend(&studio).await?;
    assert_eq!(card_state(&studio, "D").await?, "draining");
    assert_eq!(scaled(&ops.calls(), "student-llm3"), vec![0]);
    assert_eq!(scaled(&ops.calls(), "student-llm4"), [] as [u32; 0]);

    ops.set_engine_pods("student-llm3", 0);
    for _ in 0..2 {
        tend(&studio).await?;
    }
    assert_eq!(card_state(&studio, "D").await?, "lent");

    studio.move_to(at(11, 1));
    for _ in 0..3 {
        tend(&studio).await?;
    }
    assert_eq!(card_state(&studio, "D").await?, "serving");
    assert_eq!(scaled(&ops.calls(), "student-llm3"), vec![0, 1]);
    assert_eq!(scaled(&ops.calls(), "student-llm4"), [] as [u32; 0]);
    Ok(())
}

#[tokio::test]
async fn a_card_whose_engine_cannot_be_placed_is_never_drained() -> TestResult {
    let studio = Studio::with_cards().await?;
    studio.engines_on(&[("worker-1", 0, "student-llm3")])?;
    let asha = studio.person("Asha", Pool::Researcher).await?;
    let (_, body) = book(&studio, asha, 48, at(10, 0), at(11, 0)).await?;
    assert_eq!(body["card"], "D");

    studio.move_to(at(9, 30));
    for _ in 0..3 {
        tend(&studio).await?;
    }
    let calls = studio.card_ops()?.calls();
    assert_eq!(card_state(&studio, "D").await?, "serving");
    assert_eq!(scaled(&calls, "student-llm3"), [] as [u32; 0]);
    assert_eq!(scaled(&calls, "student-llm4"), [] as [u32; 0]);
    assert_eq!(layouts(&calls), [] as [String; 0]);
    Ok(())
}

#[tokio::test]
async fn a_reslice_that_never_succeeds_gives_the_card_back_and_fails_the_hold() -> TestResult {
    let studio = Studio::with_cards().await?;
    let ops = studio.card_ops()?;
    ops.finish_layouts_as(Some(LayoutRun::Failed));
    ops.set_engine_pods("student-llm4", 0);
    let asha = studio.person("Asha", Pool::Researcher).await?;
    let (_, body) = book(&studio, asha, 48, at(10, 0), at(11, 0)).await?;
    assert_eq!(body["card"], "D");

    studio.move_to(at(9, 30));
    for _ in 0..3 {
        tend(&studio).await?;
    }
    assert_eq!(card_state(&studio, "D").await?, "reslicing");

    studio.move_to(at(9, 45));
    ops.finish_layouts_as(None);
    tend(&studio).await?;
    assert_eq!(card_state(&studio, "D").await?, "restoring");
    assert_eq!(
        layouts(&ops.calls()).last().map(String::as_str),
        Some("0 4g.96gb\n1 4g.96gb\n")
    );
    let holds = cards::mine(studio.pool(), asha, studio.now()).await?;
    assert_eq!(holds.len(), 1);
    assert!(
        holds[0]
            .failure
            .as_deref()
            .is_some_and(|why| why.contains("re-sliced"))
    );

    ops.finish_layouts_as(Some(LayoutRun::Succeeded));
    for _ in 0..3 {
        tend(&studio).await?;
    }
    assert_eq!(card_state(&studio, "D").await?, "serving");
    assert_eq!(scaled(&ops.calls(), "student-llm4"), vec![0, 1]);
    assert_eq!(sessions(&studio).await?.len(), 0);
    Ok(())
}
