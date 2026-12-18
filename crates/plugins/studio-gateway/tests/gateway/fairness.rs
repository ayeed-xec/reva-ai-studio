use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use axum::http::StatusCode;
use futures::StreamExt;
use futures::future::try_join_all;
use serde_json::json;
use tokio::time::Instant;

use crate::support::{
    Failure, Lab, TestResult, backend, chat, lab, question, queue_wait_ms, student, words,
};

const SPEED: Duration = Duration::from_millis(25);

async fn one_slot(lab: &Lab, budget_seconds: u32) -> Result<(), Failure> {
    lab.configure(|settings| {
        settings["max_in_flight"] = json!(1);
        settings["queue_budget_seconds"] = json!(budget_seconds);
        settings["slots"] =
            json!({ "live_class": 1, "graded_work": 1, "tutor": 1, "playground": 1 });
    })
    .await?;
    Ok(())
}

async fn waiting_limits(lab: &Lab, all: u32, per_person: u32) -> Result<(), Failure> {
    lab.configure(|settings| {
        settings["max_waiting"] = json!(all);
        settings["per_user_waiting"] = json!(per_person);
    })
    .await?;
    Ok(())
}

#[tokio::test]
async fn a_persons_second_request_waits_for_their_first_instead_of_being_refused() -> TestResult {
    let lab = lab(backend()?.with_reply(words(8)).with_token_interval(SPEED)).await?;
    let ananya = student();

    let running = lab.open(chat(&ananya, &question("First"), None)?).await?;
    let again = question("Second");
    let (second, someone_else) = tokio::try_join!(lab.ask(&ananya, &again, None), async {
        lab.queue_shows(&["classes", "playground", "waiting"], 1)
            .await?;
        let someone_else = lab.ask(&student(), &question("Mine"), None).await?;
        drop(running);
        Ok::<_, Failure>(someone_else)
    })?;

    assert_eq!(second.status, StatusCode::OK, "{}", second.text);
    assert!(queue_wait_ms(&second.headers).is_some_and(|wait| wait > 0));
    assert_eq!(someone_else.status, StatusCode::OK, "{}", someone_else.text);
    assert_eq!(queue_wait_ms(&someone_else.headers), Some(0));
    Ok(())
}

#[tokio::test]
async fn a_person_with_their_share_of_the_queue_waiting_is_refused_with_a_retry_time() -> TestResult
{
    let lab = lab(backend()?.with_reply(words(8)).with_token_interval(SPEED)).await?;
    waiting_limits(&lab, 64, 1).await?;
    let ananya = student();

    let running = lab.open(chat(&ananya, &question("First"), None)?).await?;
    let again = question("Second");
    let (second, (third, someone_else)) =
        tokio::try_join!(lab.ask(&ananya, &again, None), async {
            lab.queue_shows(&["classes", "playground", "waiting"], 1)
                .await?;
            let third = lab.ask(&ananya, &question("Third"), None).await?;
            let someone_else = lab.ask(&student(), &question("Mine"), None).await?;
            drop(running);
            Ok::<_, Failure>((third, someone_else))
        })?;

    assert_eq!(third.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(third.json()?["error"]["code"], "request_in_flight");
    assert!(third.header("retry-after").is_some());
    assert_eq!(second.status, StatusCode::OK, "{}", second.text);
    assert_eq!(someone_else.status, StatusCode::OK, "{}", someone_else.text);
    Ok(())
}

#[tokio::test]
async fn a_full_queue_answers_429_with_the_position() -> TestResult {
    let lab = lab(backend()?.with_reply(words(8)).with_token_interval(SPEED)).await?;
    one_slot(&lab, 30).await?;
    waiting_limits(&lab, 1, 1).await?;

    let running = lab.open(chat(&student(), &question("Long"), None)?).await?;
    let (priya, waiting) = (student(), question("Waiting"));
    let (waited, refused) = tokio::try_join!(lab.ask(&priya, &waiting, None), async {
        lab.queue_shows(&["classes", "playground", "waiting"], 1)
            .await?;
        let refused = lab.ask(&student(), &question("Me too"), None).await?;
        drop(running);
        Ok::<_, Failure>(refused)
    })?;

    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    let error = &refused.json()?["error"];
    assert_eq!(error["code"], "queue_full");
    assert_eq!(error["position"], 2);
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|message| message.contains("number 2 in it")),
        "{error}"
    );
    assert!(refused.header("retry-after").is_some());
    assert_eq!(waited.status, StatusCode::OK, "{}", waited.text);
    let rows = lab.usage_rows(3).await?;
    assert!(rows.iter().any(|row| row.outcome == "refused"));
    Ok(())
}

#[tokio::test]
async fn a_request_still_waiting_at_the_end_of_the_budget_answers_429_and_leaves_the_queue()
-> TestResult {
    let lab = lab(backend()?.with_reply(words(400)).with_token_interval(SPEED)).await?;
    one_slot(&lab, 1).await?;

    let running = lab.open(chat(&student(), &question("Long"), None)?).await?;
    let started = Instant::now();
    let refused = lab.ask(&student(), &question("Me too"), None).await?;
    let waited = started.elapsed();
    lab.queue_shows(&["classes", "playground", "waiting"], 0)
        .await?;
    drop(running);

    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    let error = &refused.json()?["error"];
    assert_eq!(error["code"], "queue_timeout");
    assert_eq!(error["position"], 1);
    assert!(refused.header("retry-after").is_some());
    assert!(waited >= Duration::from_secs(1), "{waited:?}");
    let rows = lab.usage_rows(2).await?;
    assert!(rows.iter().any(|row| row.outcome == "refused"));
    Ok(())
}

#[tokio::test]
async fn a_queued_request_is_served_when_the_slot_frees() -> TestResult {
    let lab = lab(backend()?.with_reply(words(8)).with_token_interval(SPEED)).await?;
    one_slot(&lab, 30).await?;

    let (ananya, opening) = (student(), question("First"));
    let first = lab.ask(&ananya, &opening, None);
    let second = async {
        lab.queue_shows(&["in_flight"], 1).await?;
        lab.ask(&student(), &question("Second"), None).await
    };
    let (first, second) = tokio::try_join!(first, second)?;

    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(second.status, StatusCode::OK);
    assert!(queue_wait_ms(&second.headers).is_some_and(|wait| wait > 0));
    Ok(())
}

#[tokio::test]
async fn a_cancelled_answer_frees_its_slot_at_once() -> TestResult {
    let lab = lab(backend()?.with_reply(words(200)).with_token_interval(SPEED)).await?;
    one_slot(&lab, 30).await?;

    let running = lab.open(chat(&student(), &question("Long"), None)?).await?;
    let mut body = running.into_body().into_data_stream();
    body.next().await;
    drop(body);
    let next = lab.ask(&student(), &question("Next"), None).await?;

    assert_eq!(next.status, StatusCode::OK);
    assert_eq!(queue_wait_ms(&next.headers), Some(0));
    let rows = lab.usage_rows(2).await?;
    assert_eq!(rows[0].outcome, "cancelled");
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_live_class_request_goes_ahead_of_an_earlier_playground_request() -> TestResult {
    let lab = Arc::new(lab(backend()?.with_reply(words(6)).with_token_interval(SPEED)).await?);
    one_slot(&lab, 30).await?;
    lab.set_lab("g09-class", "live_class", 64).await?;
    let ananya = student();
    let token = lab.mint(&ananya, "g09-class").await?;

    let holder = lab.open(chat(&student(), &question("Hold"), None)?).await?;
    let playground = tokio::spawn({
        let lab = Arc::clone(&lab);
        async move {
            let reply = lab.ask(&student(), &question("Playground"), None).await?;
            Ok::<_, Failure>((reply, Instant::now()))
        }
    });
    lab.queue_shows(&["classes", "playground", "waiting"], 1)
        .await?;
    let live = tokio::spawn({
        let lab = Arc::clone(&lab);
        async move {
            let reply = lab.ask(&ananya, &question("Live"), Some(&token)).await?;
            Ok::<_, Failure>((reply, Instant::now()))
        }
    });
    lab.queue_shows(&["classes", "live_class", "waiting"], 1)
        .await?;
    drop(holder);
    let (playground, playground_done) = playground.await??;
    let (live, live_done) = live.await??;

    assert_eq!(live.status, StatusCode::OK);
    assert_eq!(playground.status, StatusCode::OK);
    assert!(live_done < playground_done);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sixty_students_finish_inside_the_budget_and_the_playground_never_delays_them() -> TestResult
{
    let lab = Arc::new(lab(backend()?.with_reply(words(8)).with_token_interval(SPEED)).await?);
    let settings = lab.configure(|_| ()).await?;
    let budget = Duration::from_secs(settings["queue_budget_seconds"].as_u64().unwrap_or(0));
    lab.set_lab("g09-class", "live_class", 64).await?;
    let class: Vec<_> = (0..60).map(|_| student()).collect();
    let tokens = try_join_all(class.iter().map(|person| lab.mint(person, "g09-class"))).await?;

    let lesson_over = Arc::new(AtomicBool::new(false));
    let playground_answers = Arc::new(AtomicUsize::new(0));
    let flood: Vec<_> = (0..16)
        .map(|_| {
            let lab = Arc::clone(&lab);
            let lesson_over = Arc::clone(&lesson_over);
            let answers = Arc::clone(&playground_answers);
            tokio::spawn(async move {
                let tinkerer = student();
                while !lesson_over.load(Ordering::Relaxed) {
                    let reply = lab
                        .ask(&tinkerer, &question("Tell me a joke"), None)
                        .await?;
                    if reply.status == StatusCode::OK {
                        answers.fetch_add(1, Ordering::Relaxed);
                    } else {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                }
                Ok::<_, Failure>(())
            })
        })
        .collect();
    lab.queue_shows(&["classes", "playground", "in_flight"], 4)
        .await?;

    let lessons = class.iter().zip(&tokens).map(|(person, token)| {
        let lab = Arc::clone(&lab);
        async move {
            let mut answers = Vec::new();
            for step in 0..3 {
                let started = Instant::now();
                let reply = lab
                    .ask(
                        person,
                        &question(&format!("Step {step} of the lab")),
                        Some(token),
                    )
                    .await?;
                answers.push((
                    reply.status,
                    queue_wait_ms(&reply.headers),
                    started.elapsed(),
                ));
            }
            Ok::<_, Failure>(answers)
        }
    });
    let answers: Vec<_> = try_join_all(lessons).await?.into_iter().flatten().collect();
    lesson_over.store(true, Ordering::Relaxed);
    for tinkerer in flood {
        tinkerer.await??;
    }

    assert_eq!(answers.len(), 180);
    assert!(
        answers
            .iter()
            .all(|(status, _, _)| *status == StatusCode::OK)
    );
    assert!(
        answers.iter().all(|(_, wait, _)| *wait == Some(0)),
        "a live-class request waited in the queue"
    );
    assert!(answers.iter().all(|(_, _, took)| *took < budget));
    assert!(playground_answers.load(Ordering::Relaxed) > 0);
    Ok(())
}
