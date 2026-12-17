use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_plugin::{Caller, Clock};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime, UtcOffset};
use uuid::Uuid;

use crate::support::{
    Failure, Lab, TestResult, admin, backend, lab, lab_served_at, question, student, words,
};

const CHAT: &str = "/api/gateway/v1/chat/completions";
const MODELS: &str = "/api/gateway/v1/models";
const KEYS: &str = "/api/gateway/access-keys";
const SETTINGS: &str = "/api/gateway/access-keys/settings";
const EVERYONE: &str = "/api/gateway/access-keys/all";
const GUIDE: &str = "/api/gateway/access-keys/guide";
const USAGE: &str = "/api/gateway/access-keys/usage";

fn ist() -> Result<UtcOffset, Failure> {
    Ok(UtcOffset::from_hms(5, 30, 0)?)
}

fn time_of(value: &Value) -> Result<OffsetDateTime, Failure> {
    Ok(OffsetDateTime::parse(
        value.as_str().ok_or("not a time")?,
        &Rfc3339,
    )?)
}

async fn rules(
    lab: &Lab,
    change: impl FnOnce(&mut Value),
) -> Result<crate::support::Reply, Failure> {
    let admin = admin();
    let mut settings = lab
        .call(&admin, Method::GET, SETTINGS, None)
        .await?
        .json()?;
    change(&mut settings);
    lab.call(&admin, Method::PUT, SETTINGS, Some(&settings))
        .await
}

async fn create(
    lab: &Lab,
    caller: &Caller,
    body: &Value,
) -> Result<crate::support::Reply, Failure> {
    lab.call(caller, Method::POST, KEYS, Some(body)).await
}

async fn audited(
    lab: &Lab,
) -> Result<Vec<(Option<Uuid>, Option<Uuid>, String, OffsetDateTime)>, Failure> {
    Ok(sqlx::query_as(
        "SELECT e.actor_id, d.target_user, d.detail, e.created_at
         FROM audit_events e JOIN audit_details d ON d.audit_id = e.id
         WHERE e.method = 'ACCESS_KEY' AND e.plugin = 'gateway'
         ORDER BY e.created_at, e.id",
    )
    .fetch_all(lab.pool())
    .await?)
}

#[tokio::test]
async fn a_key_lasts_the_default_lifetime_when_none_is_chosen() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = student();

    let created = create(&lab, &ananya, &json!({ "name": "My laptop" })).await?;

    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
    let key = created.json()?;
    assert_eq!(
        time_of(&key["expires_at"])?,
        lab.clock.now() + Duration::days(90)
    );
    assert_eq!(
        key["usage"],
        json!({ "requests": 0, "refused": 0, "input_tokens": 0, "output_tokens": 0 })
    );
    Ok(())
}

#[tokio::test]
async fn a_key_can_end_on_a_chosen_date_within_the_longest_lifetime() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = student();
    let today = lab.clock.now().to_offset(ist()?).date();
    let chosen = today + Duration::days(10);

    let created = create(
        &lab,
        &ananya,
        &json!({ "name": "Project", "expires_on": chosen.to_string() }),
    )
    .await?;
    let too_far = create(
        &lab,
        &ananya,
        &json!({ "name": "Project", "expires_on": (today + Duration::days(181)).to_string() }),
    )
    .await?;
    let past = create(
        &lab,
        &ananya,
        &json!({ "name": "Project", "expires_on": (today - Duration::days(1)).to_string() }),
    )
    .await?;
    let both = create(
        &lab,
        &ananya,
        &json!({ "name": "Project", "expires_on": chosen.to_string(), "lifetime_days": 30 }),
    )
    .await?;
    let not_a_date = create(
        &lab,
        &ananya,
        &json!({ "name": "Project", "expires_on": "next week" }),
    )
    .await?;

    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
    let expires = time_of(&created.json()?["expires_at"])?.to_offset(ist()?);
    assert_eq!(expires.date(), chosen + Duration::days(1));
    assert_eq!(expires.time(), time::Time::MIDNIGHT);
    for refused in [&too_far, &past, &both] {
        assert_eq!(
            refused.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{}",
            refused.text
        );
        assert_eq!(refused.json()?["code"], "invalid_key_lifetime");
    }
    assert!(
        too_far.json()?["message"]
            .as_str()
            .unwrap_or_default()
            .contains("at most 180 days")
    );
    assert_eq!(
        not_a_date.status,
        StatusCode::BAD_REQUEST,
        "{}",
        not_a_date.text
    );
    Ok(())
}

#[tokio::test]
async fn the_lifetimes_and_the_key_limit_follow_the_settings() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = student();
    let saved = rules(&lab, |settings| {
        settings["default_lifetime_days"] = json!(7);
        settings["max_lifetime_days"] = json!(30);
        settings["keys_per_person"] = json!(2);
    })
    .await?;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);

    let default = create(&lab, &ananya, &json!({ "name": "One" })).await?;
    let too_long = lab.create_key(&ananya, "Two", 31).await?;
    let longest = lab.create_key(&ananya, "Two", 30).await?;
    let third = lab.create_key(&ananya, "Three", 7).await?;

    assert_eq!(
        time_of(&default.json()?["expires_at"])?,
        lab.clock.now() + Duration::days(7)
    );
    assert_eq!(
        too_long.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        too_long.text
    );
    assert_eq!(too_long.json()?["code"], "invalid_key_lifetime");
    assert_eq!(longest.status, StatusCode::CREATED, "{}", longest.text);
    assert_eq!(third.status, StatusCode::CONFLICT, "{}", third.text);
    assert_eq!(third.json()?["code"], "too_many_access_keys");
    assert!(
        third.json()?["message"]
            .as_str()
            .unwrap_or_default()
            .contains("2 access keys")
    );
    Ok(())
}

#[tokio::test]
async fn the_key_rules_start_with_safe_defaults_and_list_every_role() -> TestResult {
    let lab = lab(backend()?).await?;

    let settings = lab.call(&admin(), Method::GET, SETTINGS, None).await?;

    assert_eq!(settings.status, StatusCode::OK, "{}", settings.text);
    let settings = settings.json()?;
    assert_eq!(settings["default_lifetime_days"], 90);
    assert_eq!(settings["max_lifetime_days"], 180);
    assert_eq!(settings["keys_per_person"], 5);
    assert_eq!(settings["requests_per_minute"], 60);
    assert_eq!(settings["lab_priority"], true);
    assert_eq!(settings["pause_in_restricted_labs"], true);
    assert_eq!(
        settings["ranges"]["keys_per_person"],
        json!({ "min": 1, "max": 50 })
    );
    let roles: Vec<&str> = settings["role_budgets"]
        .as_array()
        .ok_or("no roles")?
        .iter()
        .filter_map(|role| role["role"].as_str())
        .collect();
    for role in [
        "student",
        "faculty",
        "admin",
        "management",
        "researcher",
        "inference_only",
    ] {
        assert!(roles.contains(&role), "{role} is missing from {roles:?}");
    }
    assert!(
        settings["role_budgets"]
            .as_array()
            .ok_or("no roles")?
            .iter()
            .all(|role| role["daily_tokens"].is_null())
    );
    Ok(())
}

#[tokio::test]
async fn key_rules_outside_their_ranges_are_refused_and_nothing_changes() -> TestResult {
    let lab = lab(backend()?).await?;
    let changes: [fn(&mut Value); 7] = [
        |settings| settings["default_lifetime_days"] = json!(0),
        |settings| settings["max_lifetime_days"] = json!(366),
        |settings| {
            settings["default_lifetime_days"] = json!(120);
            settings["max_lifetime_days"] = json!(60);
        },
        |settings| settings["keys_per_person"] = json!(51),
        |settings| settings["requests_per_minute"] = json!(6001),
        |settings| settings["role_budgets"] = json!([{ "role": "student", "daily_tokens": 10 }]),
        |settings| settings["role_budgets"] = json!([{ "role": "wizard", "daily_tokens": 50000 }]),
    ];

    for change in changes {
        let refused = rules(&lab, change).await?;
        assert_eq!(
            refused.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{}",
            refused.text
        );
        assert_eq!(refused.json()?["code"], "invalid_settings");
    }

    let after = lab
        .call(&admin(), Method::GET, SETTINGS, None)
        .await?
        .json()?;
    assert_eq!(after["default_lifetime_days"], 90);
    assert_eq!(after["max_lifetime_days"], 180);
    assert_eq!(after["keys_per_person"], 5);
    assert_eq!(after["requests_per_minute"], 60);
    assert_eq!(audited(&lab).await?, Vec::new());
    Ok(())
}

#[tokio::test]
async fn saving_the_key_rules_keeps_them_and_writes_what_changed_to_the_audit_log() -> TestResult {
    let lab = lab(backend()?).await?;

    let saved = rules(&lab, |settings| {
        settings["requests_per_minute"] = json!(30);
        settings["lab_priority"] = json!(false);
        settings["role_budgets"] = json!([
            { "role": "student", "daily_tokens": 200_000 },
            { "role": "inference_only", "daily_tokens": 50_000 }
        ]);
    })
    .await?;
    let cleared = rules(&lab, |settings| {
        settings["role_budgets"] = json!([{ "role": "inference_only", "daily_tokens": null }]);
    })
    .await?;

    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    let saved = saved.json()?;
    assert_eq!(saved["requests_per_minute"], 30);
    assert_eq!(saved["lab_priority"], false);
    let budget = |settings: &Value, role: &str| {
        settings["role_budgets"]
            .as_array()
            .and_then(|roles| roles.iter().find(|entry| entry["role"] == role))
            .map(|entry| entry["daily_tokens"].clone())
    };
    assert_eq!(budget(&saved, "student"), Some(json!(200_000)));
    assert_eq!(budget(&saved, "inference_only"), Some(json!(50_000)));
    let cleared = cleared.json()?;
    assert_eq!(budget(&cleared, "student"), Some(json!(200_000)));
    assert_eq!(budget(&cleared, "inference_only"), Some(json!(null)));
    let details: Vec<String> = audited(&lab)
        .await?
        .into_iter()
        .map(|entry| entry.2)
        .collect();
    assert_eq!(details.len(), 2, "{details:?}");
    assert!(
        details[0].starts_with("Changed the access key rules: "),
        "{details:?}"
    );
    assert!(
        details[0].contains("requests per minute for each key 60 to 30"),
        "{details:?}"
    );
    assert!(
        details[0].contains("class work goes before access keys off"),
        "{details:?}"
    );
    assert!(
        details[0].contains("daily access key tokens for Student no limit to 200,000"),
        "{details:?}"
    );
    assert!(
        details[1].contains("daily access key tokens for Inference only 50,000 to no limit"),
        "{details:?}"
    );
    Ok(())
}

#[tokio::test]
async fn only_an_administrator_reads_or_changes_the_rules_and_sees_everyones_keys() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = student();
    let key = lab.create_key(&ananya, "My laptop", 30).await?.json()?["id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();

    let attempts = [
        lab.call(&ananya, Method::GET, SETTINGS, None).await?,
        lab.call(&ananya, Method::PUT, SETTINGS, Some(&json!({})))
            .await?,
        lab.call(&ananya, Method::GET, EVERYONE, None).await?,
        lab.call(&ananya, Method::GET, USAGE, None).await?,
        lab.call(
            &ananya,
            Method::POST,
            &format!("{KEYS}/{key}/revoke"),
            Some(&json!({ "reason": "Mine anyway" })),
        )
        .await?,
    ];

    for attempt in &attempts {
        assert_eq!(attempt.status, StatusCode::FORBIDDEN, "{}", attempt.text);
    }
    let still = lab.call(&ananya, Method::GET, KEYS, None).await?.json()?;
    assert_eq!(still["keys"].as_array().map(Vec::len), Some(1));
    Ok(())
}

#[tokio::test]
async fn people_of_every_role_can_create_a_key_and_reach_the_models_with_it() -> TestResult {
    let lab = lab(backend()?).await?;

    for role in [
        "student",
        "faculty",
        "admin",
        "management",
        "researcher",
        "inference_only",
    ] {
        let person = lab.person_in(role, None, &[]).await?;
        let secret = lab.key_secret(&person).await?;

        let models = lab.with_key(&secret, Method::GET, MODELS, None).await?;
        let answer = lab
            .with_key(&secret, Method::POST, CHAT, Some(&question("Hi")))
            .await?;

        assert_eq!(models.status, StatusCode::OK, "{role}: {}", models.text);
        assert_eq!(answer.status, StatusCode::OK, "{role}: {}", answer.text);
    }
    Ok(())
}

#[tokio::test]
async fn each_key_shows_its_own_requests_and_tokens() -> TestResult {
    let lab = lab(backend()?.with_reply(words(12))).await?;
    let ananya = lab.enrolled_student().await?;
    let laptop = lab.create_key(&ananya, "Laptop", 90).await?.json()?;
    let editor = lab.create_key(&ananya, "Editor", 90).await?.json()?;
    let secret = |key: &Value| key["secret"].as_str().unwrap_or_default().to_owned();
    for _ in 0..2 {
        let answer = lab
            .with_key(&secret(&laptop), Method::POST, CHAT, Some(&question("Hi")))
            .await?;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    }
    lab.with_key(
        &secret(&editor),
        Method::POST,
        CHAT,
        Some(&question("Hello there")),
    )
    .await?;
    lab.settled(ananya.user().as_uuid(), 3).await?;

    let listed = lab.call(&ananya, Method::GET, KEYS, None).await?.json()?;

    let usage_of = |name: &str| {
        listed["keys"]
            .as_array()
            .and_then(|keys| keys.iter().find(|key| key["name"] == name))
            .map(|key| key["usage"].clone())
            .unwrap_or_default()
    };
    assert_eq!(usage_of("Laptop")["requests"], 2);
    assert_eq!(usage_of("Editor")["requests"], 1);
    assert_eq!(usage_of("Laptop")["output_tokens"], 24);
    assert_eq!(usage_of("Editor")["output_tokens"], 12);
    assert!(
        usage_of("Laptop")["input_tokens"]
            .as_i64()
            .unwrap_or_default()
            > 0
    );
    assert_eq!(usage_of("Laptop")["refused"], 0);
    Ok(())
}

#[tokio::test]
async fn an_administrator_sees_every_key_with_its_owner_role_state_and_usage() -> TestResult {
    let lab = lab(backend()?.with_reply(words(5))).await?;
    let ananya = lab.enrolled_student().await?;
    let meera = lab.person_in("faculty", None, &[]).await?;
    let used = lab.create_key(&ananya, "Used", 90).await?.json()?;
    let short = lab.create_key(&ananya, "Short", 1).await?;
    assert_eq!(short.status, StatusCode::CREATED, "{}", short.text);
    let gone = lab.create_key(&meera, "Gone", 90).await?.json()?["id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    lab.call(&meera, Method::DELETE, &format!("{KEYS}/{gone}"), None)
        .await?;
    lab.with_key(
        used["secret"].as_str().unwrap_or_default(),
        Method::POST,
        CHAT,
        Some(&question("Hi")),
    )
    .await?;
    lab.settled(ananya.user().as_uuid(), 1).await?;
    lab.clock.advance(Duration::days(2));

    let everyone = lab.call(&admin(), Method::GET, EVERYONE, None).await?;
    let active = lab
        .call(
            &admin(),
            Method::GET,
            &format!("{EVERYONE}?state=active"),
            None,
        )
        .await?;
    let hers = lab
        .call(
            &admin(),
            Method::GET,
            &format!("{EVERYONE}?user={}", meera.user().as_uuid()),
            None,
        )
        .await?;

    assert_eq!(everyone.status, StatusCode::OK, "{}", everyone.text);
    let everyone = everyone.json()?;
    let named = |name: &str| {
        everyone["keys"]
            .as_array()
            .and_then(|keys| keys.iter().find(|key| key["name"] == name))
            .cloned()
            .unwrap_or_default()
    };
    assert_eq!(everyone["keys"].as_array().map(Vec::len), Some(3));
    assert_eq!(everyone["truncated"], false);
    assert_eq!(named("Used")["state"], "active");
    assert_eq!(named("Used")["owner"]["user_id"], json!(ananya.user()));
    assert_eq!(named("Used")["owner"]["role"], "student");
    assert_eq!(named("Used")["owner"]["role_name"], "Student");
    assert_eq!(named("Used")["owner"]["disabled"], false);
    assert!(
        named("Used")["owner"]["display_name"]
            .as_str()
            .is_some_and(|name| name.starts_with("student-"))
    );
    assert_eq!(named("Used")["usage"]["requests"], 1);
    assert_eq!(named("Used")["usage"]["output_tokens"], 5);
    assert!(named("Used")["last_used_at"].is_string());
    assert_eq!(named("Short")["state"], "expired");
    assert_eq!(named("Gone")["state"], "revoked");
    assert_eq!(named("Gone")["owner"]["role_name"], "Faculty");
    assert!(named("Gone")["revoked_at"].is_string());
    assert_eq!(named("Gone")["revoke_reason"], json!(null));
    assert!(named("Used").get("secret").is_none() && named("Used").get("token_hash").is_none());
    let active = active.json()?;
    assert_eq!(active["keys"].as_array().map(Vec::len), Some(1));
    assert_eq!(active["keys"][0]["name"], "Used");
    let hers = hers.json()?;
    assert_eq!(hers["keys"].as_array().map(Vec::len), Some(1));
    assert_eq!(hers["keys"][0]["name"], "Gone");
    Ok(())
}

#[tokio::test]
async fn an_administrator_revokes_any_key_with_a_reason_and_it_stops_at_once() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = lab.enrolled_student().await?;
    let boss = lab
        .person_in("admin", None, &[studio_gateway::CONFIGURE])
        .await?;
    let created = lab
        .create_key(&ananya, "Shared by mistake", 90)
        .await?
        .json()?;
    let secret = created["secret"].as_str().unwrap_or_default().to_owned();
    let revoke = format!(
        "{KEYS}/{}/revoke",
        created["id"].as_str().unwrap_or_default()
    );
    let before = lab.with_key(&secret, Method::GET, MODELS, None).await?;

    let unexplained = lab
        .call(
            &boss,
            Method::POST,
            &revoke,
            Some(&json!({ "reason": "  " })),
        )
        .await?;
    let revoked = lab
        .call(
            &boss,
            Method::POST,
            &revoke,
            Some(&json!({ "reason": "The key was posted in a public repository" })),
        )
        .await?;
    let again = lab
        .call(
            &boss,
            Method::POST,
            &revoke,
            Some(&json!({ "reason": "Twice" })),
        )
        .await?;
    let after = lab.with_key(&secret, Method::GET, MODELS, None).await?;
    let listed = lab.call(&boss, Method::GET, EVERYONE, None).await?.json()?;
    let own = lab.call(&ananya, Method::GET, KEYS, None).await?.json()?;

    assert_eq!(before.status, StatusCode::OK, "{}", before.text);
    assert_eq!(
        unexplained.status,
        StatusCode::BAD_REQUEST,
        "{}",
        unexplained.text
    );
    assert_eq!(revoked.status, StatusCode::NO_CONTENT, "{}", revoked.text);
    assert_eq!(again.status, StatusCode::NOT_FOUND, "{}", again.text);
    assert_eq!(after.status, StatusCode::UNAUTHORIZED, "{}", after.text);
    assert_eq!(listed["keys"][0]["state"], "revoked");
    assert_eq!(
        listed["keys"][0]["revoke_reason"],
        "The key was posted in a public repository"
    );
    assert!(
        listed["keys"][0]["revoked_by"]
            .as_str()
            .is_some_and(|name| name.starts_with("admin "))
    );
    assert_eq!(own["keys"].as_array().map(Vec::len), Some(0));
    Ok(())
}

#[tokio::test]
async fn creating_revoking_and_expiry_are_written_to_the_audit_log() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = lab.enrolled_student().await?;
    let boss = lab
        .person_in("admin", None, &[studio_gateway::CONFIGURE])
        .await?;
    let own = lab.create_key(&ananya, "Mine", 30).await?.json()?["id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let taken = lab.create_key(&ananya, "Taken", 30).await?.json()?["id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let lapsing = lab.create_key(&ananya, "Lapsing", 1).await?.json()?;
    let expires = time_of(&lapsing["expires_at"])?;

    lab.call(&ananya, Method::DELETE, &format!("{KEYS}/{own}"), None)
        .await?;
    lab.call(
        &boss,
        Method::POST,
        &format!("{KEYS}/{taken}/revoke"),
        Some(&json!({ "reason": "Left the course" })),
    )
    .await?;
    lab.clock.advance(Duration::days(3));
    lab.call(&boss, Method::GET, EVERYONE, None).await?;
    lab.call(&boss, Method::GET, EVERYONE, None).await?;

    let entries = audited(&lab).await?;
    let student = Some(ananya.user().as_uuid());
    let details: Vec<&str> = entries.iter().map(|entry| entry.2.as_str()).collect();
    assert_eq!(entries.len(), 6, "{details:?}");
    assert!(
        details[0].starts_with("Created access key \"Mine\", valid until "),
        "{details:?}"
    );
    assert!(
        details[1].starts_with("Created access key \"Taken\""),
        "{details:?}"
    );
    assert!(
        details[2].starts_with("Created access key \"Lapsing\""),
        "{details:?}"
    );
    assert!(
        entries[..3]
            .iter()
            .all(|entry| entry.0 == student && entry.1 == student)
    );
    let find = |detail: &str| entries.iter().find(|entry| entry.2 == detail).cloned();
    let mine =
        find("Revoked access key \"Mine\"").ok_or("the owner's revocation is not audited")?;
    assert_eq!((mine.0, mine.1), (student, student));
    let taken = find("Revoked access key \"Taken\": Left the course")
        .ok_or("the admin's revocation is not audited")?;
    assert_eq!((taken.0, taken.1), (Some(boss.user().as_uuid()), student));
    let lapsed = find("Access key \"Lapsing\" expired").ok_or("the expiry is not audited")?;
    assert_eq!((lapsed.0, lapsed.1), (None, student));
    assert_eq!(lapsed.3, expires);
    Ok(())
}

#[tokio::test]
async fn disabling_an_account_marks_its_keys_revoked_with_the_reason() -> TestResult {
    let lab = lab(backend()?).await?;
    let ananya = lab.enrolled_student().await?;
    let secret = lab.key_secret(&ananya).await?;
    lab.create_key(&ananya, "Second", 30).await?;

    lab.state.publish(&studio_plugin::events::AccountDisabled {
        user: ananya.user(),
    });
    let mut held = Value::Null;
    for _ in 0..80 {
        held = lab
            .call(&admin(), Method::GET, EVERYONE, None)
            .await?
            .json()?;
        if held["keys"]
            .as_array()
            .is_some_and(|keys| keys.iter().all(|key| key["state"] == "revoked"))
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let after = lab.with_key(&secret, Method::GET, MODELS, None).await?;

    assert_eq!(held["keys"].as_array().map(Vec::len), Some(2));
    for key in held["keys"].as_array().ok_or("no keys")? {
        assert_eq!(key["state"], "revoked");
        assert_eq!(key["revoke_reason"], "The account was disabled.");
    }
    assert_eq!(after.status, StatusCode::UNAUTHORIZED, "{}", after.text);
    let details: Vec<String> = audited(&lab)
        .await?
        .into_iter()
        .map(|entry| entry.2)
        .collect();
    assert!(
        details.contains(&"Revoked 2 access keys because the account was disabled".to_owned()),
        "{details:?}"
    );
    Ok(())
}

#[tokio::test]
async fn the_guide_gives_the_live_address_the_rules_and_the_role_budget() -> TestResult {
    let lab = lab_served_at(
        backend()?.with_reply(words(7)),
        "https://studio.example.org/",
    )
    .await?;
    let ananya = lab.enrolled_student().await?;
    rules(&lab, |settings| {
        settings["role_budgets"] = json!([{ "role": "student", "daily_tokens": 40_000 }]);
    })
    .await?;
    let secret = lab.key_secret(&ananya).await?;
    lab.with_key(&secret, Method::POST, CHAT, Some(&question("Hi")))
        .await?;
    lab.settled(ananya.user().as_uuid(), 1).await?;

    let guide = lab.call(&ananya, Method::GET, GUIDE, None).await?;
    let with_key = lab.with_key(&secret, Method::GET, GUIDE, None).await?;

    assert_eq!(guide.status, StatusCode::OK, "{}", guide.text);
    let guide = guide.json()?;
    assert_eq!(
        guide["base_url"],
        "https://studio.example.org/api/gateway/v1"
    );
    assert_eq!(guide["keys_per_person"], 5);
    assert_eq!(guide["default_lifetime_days"], 90);
    assert_eq!(guide["max_lifetime_days"], 180);
    assert_eq!(guide["requests_per_minute"], 60);
    assert_eq!(guide["role"], "Student");
    assert_eq!(guide["daily_tokens"], 40_000);
    assert!(guide["used_today"].as_i64().unwrap_or_default() >= 7);
    assert!(time_of(&guide["resets_at"])? > lab.clock.now());
    assert_eq!(with_key.status, StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn the_guide_leaves_the_address_to_the_page_when_the_host_has_none() -> TestResult {
    let lab = lab(backend()?).await?;

    let guide = lab
        .call(&student(), Method::GET, GUIDE, None)
        .await?
        .json()?;

    assert_eq!(guide["base_url"], json!(null));
    assert_eq!(guide["daily_tokens"], json!(null));
    assert_eq!(guide["used_today"], 0);
    Ok(())
}

#[tokio::test]
async fn usage_is_reported_by_key_and_by_person_for_a_range_of_days() -> TestResult {
    let lab = lab(backend()?.with_reply(words(10))).await?;
    let ananya = lab.enrolled_student().await?;
    let ravi = lab.enrolled_student().await?;
    let first = lab.create_key(&ananya, "First", 90).await?.json()?;
    let second = lab.create_key(&ananya, "Second", 90).await?.json()?;
    let his = lab.create_key(&ravi, "His", 90).await?.json()?;
    let secret = |key: &Value| key["secret"].as_str().unwrap_or_default().to_owned();
    for key in [&first, &first, &second, &his] {
        lab.with_key(&secret(key), Method::POST, CHAT, Some(&question("Hi")))
            .await?;
    }
    lab.settled(ananya.user().as_uuid(), 3).await?;
    lab.settled(ravi.user().as_uuid(), 1).await?;
    let today = lab.clock.now().to_offset(ist()?).date();

    let report = lab.call(&admin(), Method::GET, USAGE, None).await?;
    let earlier = lab
        .call(
            &admin(),
            Method::GET,
            &format!(
                "{USAGE}?from={}&to={}",
                today - Duration::days(9),
                today - Duration::days(1)
            ),
            None,
        )
        .await?;
    let backwards = lab
        .call(
            &admin(),
            Method::GET,
            &format!("{USAGE}?from={today}&to={}", today - Duration::days(1)),
            None,
        )
        .await?;

    assert_eq!(report.status, StatusCode::OK, "{}", report.text);
    let report = report.json()?;
    assert_eq!(report["to"], today.to_string());
    assert_eq!(report["totals"]["requests"], 4);
    assert_eq!(report["totals"]["output_tokens"], 40);
    assert_eq!(report["by_key"].as_array().map(Vec::len), Some(3));
    assert_eq!(report["by_key"][0]["name"], "First");
    assert_eq!(report["by_key"][0]["requests"], 2);
    assert_eq!(report["by_key"][0]["role"], "Student");
    assert_eq!(report["by_person"].as_array().map(Vec::len), Some(2));
    assert_eq!(report["by_person"][0]["user_id"], json!(ananya.user()));
    assert_eq!(report["by_person"][0]["keys"], 2);
    assert_eq!(report["by_person"][0]["requests"], 3);
    assert_eq!(report["by_person"][1]["requests"], 1);
    assert_eq!(report["truncated"], false);
    assert_eq!(earlier.json()?["by_key"].as_array().map(Vec::len), Some(0));
    assert_eq!(
        backwards.status,
        StatusCode::BAD_REQUEST,
        "{}",
        backwards.text
    );
    Ok(())
}

#[tokio::test]
async fn a_refused_request_counts_as_a_request_of_the_key_but_spends_no_tokens() -> TestResult {
    let lab = lab(backend()?.with_reply(words(4))).await?;
    lab.enforce_budgets(true)?;
    let ananya = lab.enrolled_student().await?;
    let user = ananya.user().as_uuid();
    lab.set_budget(&json!({
        "target": { "kind": "person", "id": user },
        "period": "day",
        "measure": "output",
        "limit_tokens": 4,
        "warn_percent": 80,
        "reason": "A small budget for the test"
    }))
    .await?;
    let secret = lab.key_secret(&ananya).await?;

    let answered = lab
        .with_key(&secret, Method::POST, CHAT, Some(&question("Hi")))
        .await?;
    lab.settled(user, 1).await?;
    let refused = lab
        .with_key(&secret, Method::POST, CHAT, Some(&question("Hi")))
        .await?;
    lab.settled(user, 2).await?;
    let listed = lab.call(&ananya, Method::GET, KEYS, None).await?.json()?;

    assert_eq!(answered.status, StatusCode::OK, "{}", answered.text);
    assert_eq!(
        refused.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        refused.text
    );
    assert_eq!(listed["keys"][0]["usage"]["requests"], 2);
    assert_eq!(listed["keys"][0]["usage"]["refused"], 1);
    assert_eq!(listed["keys"][0]["usage"]["output_tokens"], 4);
    Ok(())
}
