use axum::http::{Method, StatusCode};
use futures::future::join_all;
use serde_json::{Value, json};
use studio_plugin::{Caller, Clock};
use time::{Duration, OffsetDateTime};

use crate::metering_sources::chat_page;
use crate::support::{Failure, Lab, TestResult, admin, backend, lab, question, student, words};

const BUDGETS: &str = "/api/gateway/budgets";

fn person_budget(user: &Caller, period: &str, measure: &str, limit: Option<i64>) -> Value {
    json!({
        "target": { "kind": "person", "id": user.user().as_uuid() },
        "period": period,
        "measure": measure,
        "limit_tokens": limit,
        "warn_percent": 50,
        "reason": "Exam week adjustment"
    })
}

async fn four_word_lab() -> Result<Lab, Failure> {
    lab(backend()?.with_reply(["one", " two", " three", " four"])).await
}

async fn spend(
    lab: &Lab,
    user: &Caller,
    period: &str,
) -> Result<(i64, Option<OffsetDateTime>), Failure> {
    Ok(sqlx::query_as(
        "SELECT coalesce(sum(output_tokens), 0)::bigint, max(warned_at)
         FROM gateway_budget_spend WHERE user_id = $1 AND period = $2::gateway_budget_period",
    )
    .bind(user.user().as_uuid())
    .bind(period)
    .fetch_one(lab.pool())
    .await?)
}

#[tokio::test]
async fn the_hard_stop_refuses_with_a_friendly_message_and_the_reset_time() -> TestResult {
    let lab = four_word_lab().await?;
    lab.enforce_budgets(true)?;
    let ananya = student();
    let user = ananya.user().as_uuid();
    lab.set_budget(&person_budget(&ananya, "day", "output", Some(6)))
        .await?;

    let first = lab.ask(&ananya, &question("Hello"), None).await?;
    lab.settled(user, 1).await?;
    let second = lab.ask(&ananya, &question("Hello again"), None).await?;
    lab.settled(user, 2).await?;
    let third = lab.ask(&ananya, &question("And again"), None).await?;

    assert_eq!(first.status, StatusCode::OK, "{}", first.text);
    assert_eq!(second.status, StatusCode::OK, "{}", second.text);
    assert_eq!(second.header("x-studio-max-tokens"), Some("2"));
    assert_eq!(
        third.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        third.text
    );
    let error = third.json()?["error"].clone();
    assert_eq!(error["code"], "budget_exhausted");
    let message = error["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("daily AI budget: 6 of 6 output tokens"),
        "{message}"
    );
    assert!(
        message.contains("at midnight IST tonight, in 9 hours 30 minutes"),
        "{message}"
    );
    assert_eq!(third.header("retry-after"), Some("34201"));
    assert_eq!(spend(&lab, &ananya, "day").await?.0, 6);
    Ok(())
}

#[tokio::test]
async fn measure_only_mode_counts_but_never_refuses() -> TestResult {
    let lab = four_word_lab().await?;
    let ananya = student();
    let user = ananya.user().as_uuid();
    lab.set_budget(&person_budget(&ananya, "day", "output", Some(6)))
        .await?;

    let mut statuses = Vec::new();
    for count in 1..=3 {
        statuses.push(lab.ask(&ananya, &question("Hello"), None).await?.status);
        lab.settled(user, count).await?;
    }
    let mine = lab
        .call(
            &with_usage(&ananya),
            Method::GET,
            "/api/gateway/usage/me",
            None,
        )
        .await?;

    assert_eq!(statuses, [StatusCode::OK; 3]);
    assert_eq!(spend(&lab, &ananya, "day").await?, (12, None));
    assert_eq!(mine.status, StatusCode::OK, "{}", mine.text);
    let mine = mine.json()?;
    assert_eq!(mine["enforced"], false);
    assert_eq!(mine["budgets"][0]["used_tokens"], 12);
    assert_eq!(mine["budgets"][0]["remaining_tokens"], 0);
    assert_eq!(mine["today"]["output_tokens"], 12);
    Ok(())
}

fn with_usage(person: &Caller) -> Caller {
    Caller::new(
        person.user(),
        [studio_gateway::USE, studio_gateway::VIEW_OWN_USAGE],
    )
}

#[tokio::test]
async fn parallel_requests_cannot_spend_past_the_budget() -> TestResult {
    let lab = lab(backend()?.with_reply(words(100))).await?;
    lab.enforce_budgets(true)?;
    let ananya = student();
    let user = ananya.user().as_uuid();
    lab.set_budget(&person_budget(&ananya, "day", "output", Some(300)))
        .await?;

    let answers = join_all((0..10).map(|_| chat_page(&lab, user, "Write a long essay", 100))).await;

    let answered: Vec<u32> = answers
        .iter()
        .filter_map(|answer| answer.as_ref().ok().copied())
        .collect();
    let refused = answers
        .iter()
        .filter_map(|answer| answer.as_ref().err())
        .filter(|error| error.to_string().contains("daily AI budget"))
        .count();
    assert_eq!(answered, [100, 100, 100]);
    assert_eq!(refused, 7);
    lab.settled(user, 10).await?;
    assert_eq!(spend(&lab, &ananya, "day").await?.0, 300);
    let reserved: (i64, i64) = sqlx::query_as(
        "SELECT reserved_input, reserved_output FROM gateway_budget_spend
         WHERE user_id = $1 AND period = 'day'",
    )
    .bind(user)
    .fetch_one(lab.pool())
    .await?;
    assert_eq!(reserved, (0, 0));
    Ok(())
}

async fn warned_spend(
    lab: &Lab,
    user: &Caller,
    period: &str,
) -> Result<(i64, Option<OffsetDateTime>), Failure> {
    let started = tokio::time::Instant::now();
    loop {
        let found = spend(lab, user, period).await?;
        if found.1.is_some() || started.elapsed() > std::time::Duration::from_secs(5) {
            return Ok(found);
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn the_soft_warning_is_marked_once_per_period() -> TestResult {
    let lab = four_word_lab().await?;
    lab.enforce_budgets(true)?;
    let ananya = student();
    let user = ananya.user().as_uuid();
    lab.set_budget(&person_budget(&ananya, "day", "output", Some(10)))
        .await?;

    lab.ask(&ananya, &question("first"), None).await?;
    lab.settled(user, 1).await?;
    let after_first = spend(&lab, &ananya, "day").await?;
    lab.ask(&ananya, &question("second"), None).await?;
    lab.settled(user, 2).await?;
    let after_second = warned_spend(&lab, &ananya, "day").await?;
    lab.clock.advance(Duration::minutes(5));
    lab.ask(&ananya, &question("third"), None).await?;
    lab.settled(user, 3).await?;
    let after_third = spend(&lab, &ananya, "day").await?;

    assert_eq!(after_first, (4, None));
    assert_eq!(after_second.0, 8);
    assert!(after_second.1.is_some());
    assert_eq!(after_third.0, 10);
    assert_eq!(after_third.1, after_second.1);
    Ok(())
}

#[tokio::test]
async fn a_daily_budget_resets_at_midnight_in_india() -> TestResult {
    let lab = four_word_lab().await?;
    lab.enforce_budgets(true)?;
    let ananya = student();
    let user = ananya.user().as_uuid();
    lab.set_budget(&person_budget(&ananya, "day", "output", Some(4)))
        .await?;
    lab.ask(&ananya, &question("first"), None).await?;
    lab.settled(user, 1).await?;

    lab.clock.advance(Duration::minutes(9 * 60 + 29));
    let before_midnight = lab.ask(&ananya, &question("late"), None).await?;
    lab.settled(user, 2).await?;
    lab.clock.advance(Duration::minutes(2));
    let after_midnight = lab.ask(&ananya, &question("next day"), None).await?;

    assert_eq!(before_midnight.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(
        before_midnight.text.contains("in 1 minute"),
        "{}",
        before_midnight.text
    );
    assert_eq!(
        after_midnight.status,
        StatusCode::OK,
        "{}",
        after_midnight.text
    );
    Ok(())
}

#[tokio::test]
async fn a_monthly_budget_resets_on_the_first_of_the_month() -> TestResult {
    let lab = four_word_lab().await?;
    lab.enforce_budgets(true)?;
    let ananya = student();
    let user = ananya.user().as_uuid();
    lab.set_budget(&person_budget(&ananya, "month", "output", Some(4)))
        .await?;
    lab.ask(&ananya, &question("one"), None).await?;
    lab.settled(user, 1).await?;

    lab.clock.advance(Duration::days(1));
    let next_day = lab.ask(&ananya, &question("two"), None).await?;
    lab.settled(user, 2).await?;
    let new_month_in_india = OffsetDateTime::new_utc(
        time::Date::from_calendar_date(2026, time::Month::December, 31)?,
        time::Time::from_hms(18, 31, 0)?,
    );
    lab.clock.advance(new_month_in_india - lab.clock.now());
    let next_month = lab.ask(&ananya, &question("three"), None).await?;

    assert_eq!(
        next_day.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        next_day.text
    );
    assert!(
        next_day.text.contains("at midnight IST on 1 January"),
        "{}",
        next_day.text
    );
    assert_eq!(next_month.status, StatusCode::OK, "{}", next_month.text);
    Ok(())
}

#[tokio::test]
async fn a_person_override_beats_batch_and_role_and_no_limit_is_a_choice() -> TestResult {
    let lab = four_word_lab().await?;
    lab.enforce_budgets(true)?;
    let batch = lab.batch("BTech CSE 2026 A").await?;
    let ananya = lab.person_in("student", Some(batch), &[]).await?;
    let ravi = lab.person_in("student", None, &[]).await?;
    let diya = lab.person_in("student", Some(batch), &[]).await?;
    lab.set_budget(&json!({
        "target": { "kind": "role", "role": "student" },
        "period": "day", "measure": "output", "limit_tokens": 4, "warn_percent": 80
    }))
    .await?;
    lab.set_budget(&json!({
        "target": { "kind": "batch", "id": batch },
        "period": "day", "measure": "output", "limit_tokens": 8, "warn_percent": 80
    }))
    .await?;
    lab.set_budget(&person_budget(&diya, "day", "output", None))
        .await?;

    let mut answered = Vec::new();
    for (name, person) in [("ananya", &ananya), ("ravi", &ravi), ("diya", &diya)] {
        let mut count = 0;
        for asked in 1..=4 {
            if lab.ask(person, &question("hi"), None).await?.status == StatusCode::OK {
                count += 1;
            }
            lab.settled(person.user().as_uuid(), asked).await?;
        }
        answered.push((name, count));
    }

    assert_eq!(answered, [("ananya", 2), ("ravi", 1), ("diya", 4)]);
    Ok(())
}

#[tokio::test]
async fn an_admin_tops_up_or_lifts_a_cap_and_every_change_is_logged() -> TestResult {
    let lab = four_word_lab().await?;
    lab.enforce_budgets(true)?;
    let ananya = student();
    let user = ananya.user().as_uuid();
    let saved = lab
        .set_budget(&person_budget(&ananya, "day", "output", Some(4)))
        .await?;
    lab.ask(&ananya, &question("one"), None).await?;
    lab.settled(user, 1).await?;
    let stopped = lab.ask(&ananya, &question("two"), None).await?;
    lab.settled(user, 2).await?;

    let topped = lab
        .call(
            &admin(),
            Method::POST,
            &format!("{BUDGETS}/people/{user}/top-up"),
            Some(&json!({ "period": "day", "tokens": 4, "reason": "Project demo" })),
        )
        .await?;
    let after_top_up = lab.ask(&ananya, &question("three"), None).await?;
    lab.settled(user, 3).await?;
    let lifted = lab
        .call(
            &admin(),
            Method::POST,
            &format!("{BUDGETS}/people/{user}/lift"),
            Some(&json!({ "period": "day", "lifted": true, "reason": "Viva today" })),
        )
        .await?;
    let after_lift = lab.ask(&ananya, &question("four"), None).await?;
    lab.settled(user, 4).await?;
    let removed = lab
        .call(
            &admin(),
            Method::DELETE,
            &format!("{BUDGETS}/{}", saved["id"].as_str().unwrap_or_default()),
            None,
        )
        .await?;
    let book = lab
        .call(&admin(), Method::GET, BUDGETS, None)
        .await?
        .json()?;

    assert_eq!(stopped.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(topped.status, StatusCode::OK, "{}", topped.text);
    assert_eq!(topped.json()?["budgets"][0]["remaining_tokens"], 4);
    assert_eq!(after_top_up.status, StatusCode::OK, "{}", after_top_up.text);
    assert_eq!(lifted.json()?["budgets"][0]["lifted"], true);
    assert_eq!(after_lift.status, StatusCode::OK, "{}", after_lift.text);
    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    assert_eq!(book["enforced"], true);
    assert_eq!(book["budgets"].as_array().map(Vec::len), Some(0));
    let actions: Vec<&str> = book["changes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|change| change["action"].as_str())
        .collect();
    assert_eq!(actions, ["removed", "lifted", "top_up", "set"]);
    assert_eq!(book["changes"][2]["reason"], "Project demo");
    assert_eq!(book["changes"][3]["after"]["limit_tokens"], 4);
    Ok(())
}

#[tokio::test]
async fn a_budget_needs_a_reason_for_a_person_and_sensible_numbers() -> TestResult {
    let lab = four_word_lab().await?;
    let ananya = student();
    let mut no_reason = person_budget(&ananya, "day", "total", Some(100));
    no_reason["reason"] = json!(" ");
    let zero = person_budget(&ananya, "day", "total", Some(0));
    let unknown_role = json!({
        "target": { "kind": "role", "role": "visitor" },
        "period": "month", "measure": "total", "limit_tokens": 10, "warn_percent": 80
    });

    let mut statuses = Vec::new();
    for body in [&no_reason, &zero, &unknown_role] {
        statuses.push(
            lab.call(&admin(), Method::PUT, BUDGETS, Some(body))
                .await?
                .status,
        );
    }
    let by_student = lab
        .call(&student(), Method::PUT, BUDGETS, Some(&no_reason))
        .await?;

    assert_eq!(statuses, [StatusCode::BAD_REQUEST; 3]);
    assert_eq!(by_student.status, StatusCode::FORBIDDEN);
    Ok(())
}

#[tokio::test]
async fn the_day_and_the_month_are_counted_together() -> TestResult {
    let lab = four_word_lab().await?;
    lab.enforce_budgets(true)?;
    let ananya = student();
    let user = ananya.user().as_uuid();
    lab.set_budget(&person_budget(&ananya, "month", "output", Some(1000)))
        .await?;

    lab.ask(&ananya, &question("hello"), None).await?;
    lab.settled(user, 1).await?;

    assert_eq!(spend(&lab, &ananya, "day").await?.0, 4);
    assert_eq!(spend(&lab, &ananya, "month").await?.0, 4);
    Ok(())
}
