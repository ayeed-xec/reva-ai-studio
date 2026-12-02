use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_gateway::USE;
use studio_plugin::{Caller, Permission, Scope};
use studio_ports::fakes::InMemoryLabAccess;
use studio_ports::roster::PersonId;
use uuid::Uuid;

use crate::support::{Lab, TestResult, backend, lab_with_access, question, student};

const TEACH_LAB: Permission = Permission::new("labs.publish");

async fn gateway_with(labs: InMemoryLabAccess) -> Result<Lab, crate::support::Failure> {
    lab_with_access(Arc::new(backend()?), Arc::new(labs)).await
}

async fn mint(
    lab: &Lab,
    caller: &Caller,
    code: &str,
) -> Result<crate::support::Reply, crate::support::Failure> {
    lab.call(
        caller,
        Method::POST,
        "/api/gateway/tokens",
        Some(&json!({ "lab_id": code })),
    )
    .await
}

#[tokio::test]
async fn a_lab_token_is_minted_only_for_a_lab_open_to_the_person() -> TestResult {
    let (enrolled, outsider) = (student(), student());
    let labs = InMemoryLabAccess::new();
    labs.open_to(
        "g21",
        Uuid::now_v7(),
        PersonId::from_uuid(enrolled.user().as_uuid()),
    );
    let gateway = gateway_with(labs).await?;

    let minted = mint(&gateway, &enrolled, "g21").await?;
    let other_batch = mint(&gateway, &outsider, "g21").await?;
    let made_up = mint(&gateway, &enrolled, "g99-bigger-caps").await?;

    assert_eq!(minted.status, StatusCode::CREATED, "{}", minted.text);
    for refused in [&other_batch, &made_up] {
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text);
        assert_eq!(refused.json()?["code"], "lab_not_open");
    }
    assert_eq!(
        other_batch.json()?["message"],
        "This lab is not open to you. Open it from your lab list; if it is not there, ask your faculty to publish it to your batch."
    );
    Ok(())
}

#[tokio::test]
async fn a_lab_teacher_mints_a_token_for_their_lab_and_loses_it_with_the_role() -> TestResult {
    let lab_id = Uuid::now_v7();
    let labs = InMemoryLabAccess::new();
    labs.open_to("g21", lab_id, PersonId::from_uuid(Uuid::nil()));
    let gateway = gateway_with(labs).await?;
    let teacher = student().granted_on(TEACH_LAB, Scope::Lab(lab_id));
    let former = Caller::new(teacher.user(), [USE]);

    let minted = mint(&gateway, &teacher, "g21").await?;
    let secret = minted.json()?["secret"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let used = gateway
        .ask(&teacher, &question("Hi"), Some(&secret))
        .await?;
    let after_removal = gateway.ask(&former, &question("Hi"), Some(&secret)).await?;

    assert_eq!(minted.status, StatusCode::CREATED, "{}", minted.text);
    assert_eq!(used.status, StatusCode::OK, "{}", used.text);
    assert_eq!(
        after_removal.status,
        StatusCode::FORBIDDEN,
        "{}",
        after_removal.text
    );
    assert_eq!(after_removal.json()?["error"]["code"], "lab_not_open");
    Ok(())
}
