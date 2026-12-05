use std::collections::BTreeSet;

use axum::http::{Method, StatusCode};
use serde_json::Value;
use studio_gateway::VIEW_BATCH_USAGE;
use studio_plugin::{Caller, Scope};

use crate::support::{Failure, Lab, TestResult, admin, backend, lab, question, student};

const REPORT: &str = "/api/gateway/usage/report";

struct Class {
    lab: Lab,
    batch: uuid::Uuid,
    teacher: Caller,
    ananya: Caller,
    diya: Caller,
    ravi: Caller,
}

async fn class() -> Result<Class, Failure> {
    let lab = lab(backend()?.with_reply(["a", " b"])).await?;
    let batch = lab.batch("BTech CSE 2026 A").await?;
    let other = lab.batch("BTech CSE 2026 B").await?;
    let ananya = lab.person_in("student", Some(batch), &[]).await?;
    let diya = lab.person_in("student", Some(batch), &[]).await?;
    let ravi = lab.person_in("student", Some(other), &[]).await?;
    let teacher = lab
        .person_in("faculty", None, &[])
        .await?
        .granted_on(VIEW_BATCH_USAGE, Scope::Batch(batch));
    for person in [&ananya, &diya, &ravi] {
        lab.ask(person, &question("hello"), None).await?;
        lab.settled(person.user().as_uuid(), 1).await?;
    }
    Ok(Class {
        lab,
        batch,
        teacher,
        ananya,
        diya,
        ravi,
    })
}

fn people(report: &Value) -> BTreeSet<String> {
    report["top_people"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|person| person["key"].as_str().map(str::to_owned))
        .collect()
}

fn ids(people: &[&Caller]) -> BTreeSet<String> {
    people
        .iter()
        .map(|person| person.user().as_uuid().to_string())
        .collect()
}

#[tokio::test]
async fn a_student_sees_only_their_own_usage() -> TestResult {
    let class = class().await?;

    let report = class
        .lab
        .call(&class.ananya, Method::GET, REPORT, None)
        .await?;
    let someone_else = class
        .lab
        .call(
            &class.ananya,
            Method::GET,
            &format!("/api/gateway/usage/people/{}", class.diya.user().as_uuid()),
            None,
        )
        .await?;
    let budgets = class
        .lab
        .call(&class.ananya, Method::GET, "/api/gateway/budgets", None)
        .await?;
    let mine = class
        .lab
        .call(&class.ananya, Method::GET, "/api/gateway/usage/me", None)
        .await?;

    assert_eq!(report.status, StatusCode::OK, "{}", report.text);
    let report = report.json()?;
    assert_eq!(people(&report), ids(&[&class.ananya]));
    assert_eq!(report["totals"]["requests"], 1);
    assert_eq!(someone_else.status, StatusCode::FORBIDDEN);
    assert_eq!(someone_else.json()?["code"], "not_yours_to_see");
    assert_eq!(budgets.status, StatusCode::FORBIDDEN);
    assert_eq!(mine.status, StatusCode::OK, "{}", mine.text);
    assert_eq!(mine.json()?["today"]["requests"], 1);
    Ok(())
}

#[tokio::test]
async fn faculty_see_the_batches_they_teach() -> TestResult {
    let class = class().await?;
    let ananya = class.ananya.user().as_uuid();
    let ravi = class.ravi.user().as_uuid();

    let report = class
        .lab
        .call(&class.teacher, Method::GET, REPORT, None)
        .await?;
    let in_batch = class
        .lab
        .call(
            &class.teacher,
            Method::GET,
            &format!("/api/gateway/usage/people/{ananya}"),
            None,
        )
        .await?;
    let outside = class
        .lab
        .call(
            &class.teacher,
            Method::GET,
            &format!("/api/gateway/usage/people/{ravi}"),
            None,
        )
        .await?;

    assert_eq!(report.status, StatusCode::OK, "{}", report.text);
    let report = report.json()?;
    assert_eq!(people(&report), ids(&[&class.ananya, &class.diya]));
    assert_eq!(report["totals"]["requests"], 2);
    assert_eq!(in_batch.status, StatusCode::OK, "{}", in_batch.text);
    assert_eq!(in_batch.json()?["report"]["totals"]["requests"], 1);
    assert_eq!(outside.status, StatusCode::FORBIDDEN);
    Ok(())
}

#[tokio::test]
async fn an_admin_sees_everyone_and_can_download_it() -> TestResult {
    let class = class().await?;

    let report = class.lab.call(&admin(), Method::GET, REPORT, None).await?;
    let by_role = class
        .lab
        .call(
            &admin(),
            Method::GET,
            &format!("{REPORT}?role=student"),
            None,
        )
        .await?;
    let export = class
        .lab
        .call(&admin(), Method::GET, "/api/gateway/usage/export", None)
        .await?;
    let student_export = class
        .lab
        .call(&student(), Method::GET, "/api/gateway/usage/export", None)
        .await?;

    assert_eq!(report.status, StatusCode::OK, "{}", report.text);
    let report = report.json()?;
    assert_eq!(
        people(&report),
        ids(&[&class.ananya, &class.diya, &class.ravi])
    );
    assert_eq!(report["by_batch"].as_array().map(Vec::len), Some(2));
    assert_eq!(by_role.json()?["totals"]["requests"], 3);
    assert_eq!(export.status, StatusCode::OK, "{}", export.text);
    assert_eq!(
        export.header("content-disposition"),
        Some("attachment; filename=\"token-usage-2026-11-02-to-2026-12-01.csv\"")
    );
    let lines: Vec<&str> = export.text.lines().collect();
    assert_eq!(
        lines.first().copied(),
        Some(
            "day,person_id,name,role,source,model,lab,requests,refused,input_tokens,output_tokens"
        )
    );
    assert_eq!(lines.len(), 4);
    assert!(lines[1].starts_with("2026-12-01,"), "{}", lines[1]);
    assert_eq!(student_export.status, StatusCode::FORBIDDEN);
    Ok(())
}

#[tokio::test]
async fn batch_usage_counts_only_the_students_of_the_batch() -> TestResult {
    let class = class().await?;
    let colleague = class
        .lab
        .person_in("faculty", Some(class.batch), &[])
        .await?;
    class.lab.ask(&colleague, &question("hello"), None).await?;
    class.lab.settled(colleague.user().as_uuid(), 1).await?;

    let report = class
        .lab
        .call(&class.teacher, Method::GET, REPORT, None)
        .await?;
    let own = class
        .lab
        .call(&class.ananya, Method::GET, REPORT, None)
        .await?
        .json()?;
    let everyone = class
        .lab
        .call(&admin(), Method::GET, REPORT, None)
        .await?
        .json()?;

    assert_eq!(report.status, StatusCode::OK, "{}", report.text);
    let report = report.json()?;
    assert_eq!(people(&report), ids(&[&class.ananya, &class.diya]));
    assert_eq!(report["scope"], "batches");
    assert_eq!(own["scope"], "own");
    assert_eq!(everyone["scope"], "everyone");
    Ok(())
}
