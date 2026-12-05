use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_auth::persona::Persona::{Admin, Faculty, Researcher, Student};
use studio_auth::roles;
use studio_auth::user::UserId;
use studio_people::GrantLedger;
use studio_plugin::Clock;
use time::{Duration, format_description::well_known::Rfc3339};
use uuid::Uuid;

use crate::support::{Host, Session, TestResult, roster};

struct Class {
    host: Host,
    admin: Session,
    priya: Session,
    ravi: Session,
    diya: Session,
}

async fn class() -> Result<Class, Box<dyn std::error::Error>> {
    let host = Host::start().await?;
    let admin = host.sign_in(Admin, "Fixture Admin").await?;
    let priya = host.sign_in(Faculty, "Priya Nair").await?;
    let ravi = host.sign_in(Faculty, "Ravi Kumar").await?;
    let diya = host.sign_in(Student, "Diya Patel").await?;
    sqlx::query("UPDATE users SET email = 'diya.patel@example.edu' WHERE id = $1")
        .bind(diya.user_id)
        .execute(host.pool())
        .await?;
    let batch = host.create_batch(&admin, "Year 3 Batch 1").await?;
    host.send(
        Some(&admin),
        Method::POST,
        &format!("/api/people/cohorts/{batch}/roster"),
        Some(&roster(&[(
            "R23CS0101",
            "Diya Patel",
            "diya.patel@example.edu",
        )])),
    )
    .await?;
    host.send(
        Some(&admin),
        Method::PUT,
        &format!("/api/people/cohorts/{batch}/faculty/{}", priya.user_id),
        None,
    )
    .await?;
    Ok(Class {
        host,
        admin,
        priya,
        ravi,
        diya,
    })
}

impl Class {
    async fn get(&self, who: &Session, path: &str) -> Result<Value, Box<dyn std::error::Error>> {
        let answer = self.host.send(Some(who), Method::GET, path, None).await?;
        assert_eq!(answer.status, StatusCode::OK, "{path}: {}", answer.text);
        answer.json()
    }

    async fn post(
        &self,
        who: &Session,
        path: &str,
        body: Option<&Value>,
    ) -> Result<(StatusCode, Value), Box<dyn std::error::Error>> {
        let answer = self.host.send(Some(who), Method::POST, path, body).await?;
        let status = answer.status;
        Ok((status, answer.json().unwrap_or(Value::Null)))
    }

    async fn ask(&self, hours: u32) -> Result<String, Box<dyn std::error::Error>> {
        let (status, request) = self
            .post(
                &self.diya,
                "/api/people/grants/requests",
                Some(&json!({ "hours": hours, "slice_gb": 24, "reason": "Fine-tune my model for the project" })),
            )
            .await?;
        assert_eq!(status, StatusCode::CREATED, "{request}");
        Ok(request["id"].as_str().ok_or("no id")?.to_owned())
    }

    fn in_days(&self, days: i64) -> Result<String, Box<dyn std::error::Error>> {
        Ok((self.host.clock.now() + Duration::days(days)).format(&Rfc3339)?)
    }

    async fn approve(
        &self,
        id: &str,
        hours: u32,
        days: i64,
    ) -> Result<(StatusCode, Value), Box<dyn std::error::Error>> {
        self.post(
            &self.admin,
            &format!("/api/people/grants/requests/{id}/approve"),
            Some(&json!({ "hours": hours, "expires_at": self.in_days(days)? })),
        )
        .await
    }

    async fn balance(&self) -> Result<Value, Box<dyn std::error::Error>> {
        Ok(self.get(&self.diya, "/api/people/grants/mine").await?["balance"].clone())
    }
}

#[tokio::test]
async fn a_request_goes_from_student_to_teacher_to_administrator_and_becomes_hours() -> TestResult {
    let class = class().await?;
    let id = class.ask(3).await?;

    let waiting = class.get(&class.diya, "/api/people/grants/mine").await?;
    assert_eq!(waiting["balance"]["remaining_minutes"], 0);
    assert_eq!(waiting["requests"][0]["status"], "pending");
    assert_eq!(waiting["requests"][0]["hours"], 3);

    let other = class
        .get(&class.ravi, "/api/people/grants/endorsements")
        .await?;
    assert_eq!(other["requests"].as_array().map(Vec::len), Some(0));
    let (status, refusal) = class
        .post(
            &class.ravi,
            &format!("/api/people/grants/requests/{id}/endorse"),
            None,
        )
        .await?;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(refusal["code"], "not_your_student");

    let own = class
        .get(&class.priya, "/api/people/grants/endorsements")
        .await?;
    assert_eq!(own["requests"][0]["student_name"], "Diya Patel");
    assert_eq!(own["requests"][0]["batch"], "Year 3 Batch 1");
    let (status, endorsed) = class
        .post(
            &class.priya,
            &format!("/api/people/grants/requests/{id}/endorse"),
            None,
        )
        .await?;
    assert_eq!(status, StatusCode::OK, "{endorsed}");
    assert_eq!(endorsed["status"], "endorsed");
    assert_eq!(endorsed["endorsed_by"], "Priya Nair");

    let queue = class
        .get(&class.admin, "/api/people/grants/approvals")
        .await?;
    assert_eq!(queue["requests"][0]["status"], "endorsed");
    let (status, approved) = class.approve(&id, 2, 30).await?;
    assert_eq!(status, StatusCode::OK, "{approved}");
    assert_eq!(approved["granted_hours"], 2);

    let balance = class.balance().await?;
    assert_eq!(balance["remaining_minutes"], 120);
    assert_eq!(balance["granted_minutes"], 120);
    Ok(())
}

#[tokio::test]
async fn hours_stop_counting_once_the_grant_expires() -> TestResult {
    let class = class().await?;
    let id = class.ask(4).await?;
    class.approve(&id, 4, 10).await?;
    assert_eq!(class.balance().await?["remaining_minutes"], 240);

    class.host.clock.advance(Duration::days(11));

    assert_eq!(class.balance().await?["remaining_minutes"], 0);
    Ok(())
}

#[tokio::test]
async fn hours_used_on_an_expired_grant_never_reduce_a_new_grant() -> TestResult {
    let class = class().await?;
    let ledger = GrantLedger::new(class.host.pool().clone());
    let first = class.ask(4).await?;
    class.approve(&first, 4, 10).await?;
    ledger
        .charge(
            Uuid::now_v7(),
            class.diya.user_id,
            180,
            class.host.clock.now(),
        )
        .await?;
    assert_eq!(class.balance().await?["remaining_minutes"], 60);

    class.host.clock.advance(Duration::days(11));
    let second = class.ask(2).await?;
    class.approve(&second, 2, 10).await?;

    let balance = class.balance().await?;
    assert_eq!(balance["granted_minutes"], 120);
    assert_eq!(balance["used_minutes"], 0);
    assert_eq!(balance["remaining_minutes"], 120);

    ledger
        .charge(
            Uuid::now_v7(),
            class.diya.user_id,
            30,
            class.host.clock.now(),
        )
        .await?;
    assert_eq!(class.balance().await?["remaining_minutes"], 90);
    Ok(())
}

#[tokio::test]
async fn only_one_request_can_wait_at_a_time_and_a_decline_frees_the_student_to_ask_again()
-> TestResult {
    let class = class().await?;
    let id = class.ask(2).await?;

    let (status, refusal) = class
        .post(
            &class.diya,
            "/api/people/grants/requests",
            Some(&json!({ "hours": 1, "slice_gb": 24, "reason": "More" })),
        )
        .await?;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refusal["code"], "request_already_open");

    let (status, declined) = class
        .post(
            &class.admin,
            &format!("/api/people/grants/requests/{id}/decline"),
            Some(&json!({ "note": "Use the lab hours first" })),
        )
        .await?;
    assert_eq!(status, StatusCode::OK, "{declined}");
    assert_eq!(declined["status"], "declined");
    assert_eq!(declined["decision_note"], "Use the lab hours first");
    class.ask(1).await?;

    let (status, again) = class.approve(&id, 1, 5).await?;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(again["code"], "request_already_decided");
    Ok(())
}

#[tokio::test]
async fn an_approval_needs_a_future_expiry_and_a_sensible_number_of_hours() -> TestResult {
    let class = class().await?;
    let id = class.ask(2).await?;

    let (status, past) = class.approve(&id, 2, -1).await?;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(past["code"], "invalid_request");
    let (status, none) = class.approve(&id, 0, 5).await?;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(none["code"], "invalid_request");
    Ok(())
}

#[tokio::test]
async fn each_screen_of_the_grant_flow_answers_only_the_persona_it_is_for() -> TestResult {
    let class = class().await?;
    let researcher = class.host.sign_in(Researcher, "Fixture Researcher").await?;
    let routes: [(&str, &[_], &[_]); 3] = [
        (
            "/api/people/grants/mine",
            &[&class.diya, &researcher],
            &[&class.priya],
        ),
        (
            "/api/people/grants/endorsements",
            &[&class.priya],
            &[&class.diya, &researcher],
        ),
        (
            "/api/people/grants/approvals",
            &[&class.admin],
            &[&class.priya, &researcher],
        ),
    ];

    for (path, allowed, refused) in routes {
        for &insider in allowed {
            let answer = class
                .host
                .send(Some(insider), Method::GET, path, None)
                .await?;
            assert_eq!(answer.status, StatusCode::OK, "{path}");
        }
        for &outsider in refused {
            let answer = class
                .host
                .send(Some(outsider), Method::GET, path, None)
                .await?;
            assert_eq!(answer.status, StatusCode::FORBIDDEN, "{path}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn an_administrator_cannot_decide_their_own_request() -> TestResult {
    let class = class().await?;
    let lakshmi = class.host.sign_in(Admin, "Lakshmi Anand").await?;
    roles::ensure_role(
        class.host.pool(),
        UserId::from_uuid(lakshmi.user_id),
        Researcher,
        class.host.clock.now(),
    )
    .await?;
    let (status, request) = class
        .post(
            &lakshmi,
            "/api/people/grants/requests",
            Some(&json!({ "hours": 40, "slice_gb": 48, "reason": "My own research runs" })),
        )
        .await?;
    assert_eq!(status, StatusCode::CREATED, "{request}");
    let id = request["id"].as_str().ok_or("no id")?;

    let (approved, body) = class
        .post(
            &lakshmi,
            &format!("/api/people/grants/requests/{id}/approve"),
            Some(&json!({ "hours": 40, "expires_at": class.in_days(30)? })),
        )
        .await?;
    let (declined, _) = class
        .post(
            &lakshmi,
            &format!("/api/people/grants/requests/{id}/decline"),
            Some(&json!({})),
        )
        .await?;
    let (other, _) = class.approve(id, 40, 30).await?;

    assert_eq!(approved, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "own_request");
    assert_eq!(declined, StatusCode::FORBIDDEN);
    assert_eq!(other, StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn a_researcher_asks_the_administrators_directly_and_a_student_needs_a_teacher() -> TestResult
{
    let class = class().await?;
    let researcher = class.host.sign_in(Researcher, "Fixture Researcher").await?;
    class.ask(10).await?;
    let (status, asked) = class
        .post(
            &researcher,
            "/api/people/grants/requests",
            Some(&json!({ "hours": 5, "slice_gb": 48, "reason": "Train the parser" })),
        )
        .await?;
    assert_eq!(status, StatusCode::CREATED, "{asked}");
    assert_eq!(asked["needs_support"], false);

    let endorsements = class
        .get(&class.priya, "/api/people/grants/endorsements")
        .await?;
    let names: Vec<&str> = endorsements["requests"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|request| request["student_name"].as_str())
        .collect();
    assert_eq!(names, ["Diya Patel"]);
    let approvals = class
        .get(&class.admin, "/api/people/grants/approvals")
        .await?;
    let support: Vec<(&str, bool)> = approvals["requests"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|request| {
            Some((
                request["student_name"].as_str()?,
                request["needs_support"].as_bool()?,
            ))
        })
        .collect();
    assert!(support.contains(&("Diya Patel", true)));
    assert!(support.contains(&("Fixture Researcher", false)));
    let id = asked["id"].as_str().ok_or("no id")?;
    let (status, approved) = class
        .post(
            &class.admin,
            &format!("/api/people/grants/requests/{id}/approve"),
            Some(&json!({ "hours": 5, "expires_at": class.in_days(30)? })),
        )
        .await?;
    assert_eq!(status, StatusCode::OK, "{approved}");
    assert_eq!(approved["status"], "approved");
    Ok(())
}
