use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_booking::cards;
use studio_booking::domain::names::Pool;
use studio_booking::{BOOK_CARD, BOOK_LAB_CARD, Booking, MANAGE};
use studio_compute::cards::LayoutRun;
use studio_compute::fakes::CardCall;
use studio_compute::labels::Labels;
use studio_compute::names::Namespace;
use studio_compute::provider::ComputeProvider;
use studio_compute::workload::Workload;
use studio_plugin::{Caller, Plugin, UserId};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::support::{SESSIONS, Studio, TestResult, at};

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
