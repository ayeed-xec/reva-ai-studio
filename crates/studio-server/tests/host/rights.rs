use std::num::NonZeroU32;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_auth::persona::Persona;
use studio_labs::Labs;
use studio_people::People;
use studio_plugin::Plugin;
use studio_ports::fakes::{
    InMemoryBlobStore, InMemoryModelUse, InMemoryRoster, InMemorySubmissions, InMemoryWorkProgress,
};

use crate::support::{TestResult, host};

#[tokio::test]
async fn a_lab_lead_sees_rights_on_their_lab_and_can_look_up_co_teachers() -> TestResult {
    let plugins: Vec<Box<dyn Plugin>> = vec![
        Box::new(Labs::new(
            Arc::new(InMemoryBlobStore::new()),
            Arc::new(InMemoryRoster::new()),
            Arc::new(InMemorySubmissions::new()),
            Arc::new(InMemoryWorkProgress::new()),
            Arc::new(InMemoryModelUse::new(NonZeroU32::MIN)),
        )),
        Box::new(People::new()),
    ];
    let host = host(plugins).await?;
    host.sign_in(Persona::Admin).await?;
    let lead = host.sign_in(Persona::Faculty).await?;

    let before = host
        .send_as(&lead, Method::GET, "/api/people/faculty", None)
        .await?;
    let created = host
        .send_as(
            &lead,
            Method::POST,
            "/api/labs/labs",
            Some(&json!({
                "slug": "G21",
                "title": "Kannada news classification",
                "manifest": {
                    "rung": "class_model",
                    "runtime": "browser",
                    "memory_mb": null,
                    "input_tokens": 512,
                    "output_tokens": 128,
                },
            })),
        )
        .await?;
    let lab = created.json()?["id"].clone();
    let me = host
        .send_as(&lead, Method::GET, "/api/auth/me", None)
        .await?
        .json()?;
    let after = host
        .send_as(&lead, Method::GET, "/api/people/faculty", None)
        .await?;

    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
    assert_eq!(before.status, StatusCode::FORBIDDEN);
    assert_eq!(after.status, StatusCode::OK, "{}", after.text);
    assert_eq!(
        after.json()?["faculty"][0]["display_name"],
        "Fixture Faculty"
    );
    assert_eq!(me["labs"][0]["id"], lab);
    let on_lab = &me["labs"][0]["permissions"];
    for permission in ["labs.author", "labs.manage_team", "people.list_faculty"] {
        assert!(
            on_lab
                .as_array()
                .is_some_and(|held| held.contains(&json!(permission))),
            "{permission} missing from {on_lab}"
        );
        assert!(
            me["everywhere"]
                .as_array()
                .is_some_and(|held| !held.contains(&json!(permission))),
            "{permission} is held everywhere"
        );
    }
    assert_eq!(me["batches"], json!([]));
    Ok(())
}
