use std::error::Error;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use studio_auth::persona::Persona::{Admin, Faculty, Researcher};
use studio_insights::Insights;
use studio_plugin::Plugin;
use studio_ports::fakes::ScriptedInference;
use studio_ports::inference::{ModelId, Tier};
use studio_server::runner::{JobOutcome, JobRunner};
use uuid::Uuid;

use crate::support::{Host, TestResult, host};

const STUDENT_MODEL: &str = "Llama-3.2-1B-Instruct";
const RESEARCH_MODEL: &str = "Qwen3.8-27B-FP8";
const RANGE: &str = "from=2026-11-30&to=2026-12-01";

struct Board {
    host: Host,
    admin: String,
}

async fn board() -> Result<Board, Box<dyn Error>> {
    let inference = ScriptedInference::new()
        .with_chat_model(Tier::Researcher, ModelId::new(RESEARCH_MODEL)?)
        .with_reply(["<think>weigh the figures</think>", "- Chat use", " rose."]);
    let plugins: Vec<Box<dyn Plugin>> = vec![Box::new(Insights::new(Arc::new(inference)))];
    let host = host(plugins).await?;
    let admin = host.sign_in(Admin).await?;
    Ok(Board { host, admin })
}

impl Board {
    fn pool(&self) -> &PgPool {
        self.host.pool()
    }

    async fn get_as(&self, cookie: &str, path: &str) -> Result<Value, Box<dyn Error>> {
        let answer = self.host.send_as(cookie, Method::GET, path, None).await?;
        assert_eq!(answer.status, StatusCode::OK, "{path}: {}", answer.text);
        answer.json()
    }

    async fn get(&self, path: &str) -> Result<Value, Box<dyn Error>> {
        self.get_as(&self.admin, path).await
    }

    async fn refresh(&self) -> Result<(), Box<dyn Error>> {
        self.get("/api/insights/filters").await?;
        let runner = JobRunner::new(
            self.host.state.clone(),
            Arc::clone(&self.host.metrics),
            self.host.registry.jobs(),
        );
        while let Some(outcome) = runner.tick().await? {
            assert!(
                matches!(outcome, JobOutcome::Succeeded(_)),
                "an insights job did not succeed: {outcome:?}"
            );
        }
        Ok(())
    }

    async fn run(&self, sql: &str) -> Result<(), sqlx::Error> {
        sqlx::raw_sql(sql).execute(self.pool()).await?;
        Ok(())
    }

    async fn person(&self, name: &str, role: &str) -> Result<Uuid, Box<dyn Error>> {
        let id = Uuid::now_v7();
        let email = format!("{}@reva.edu.in", name.to_lowercase());
        self.run(&format!(
            "INSERT INTO users (id, display_name, email, created_at)
             VALUES ('{id}', '{name}', '{email}', '2026-11-30T04:00:00Z');
             INSERT INTO role_assignments (id, user_id, role_id, scope, source)
             SELECT gen_random_uuid(), '{id}', roles.id, 'global', 'admin' FROM roles WHERE key = '{role}';"
        ))
        .await?;
        Ok(id)
    }

    async fn chat(
        &self,
        user: Uuid,
        model: &str,
        source: &str,
        outcome: &str,
        duration_ms: i32,
        at: &str,
    ) -> Result<(), sqlx::Error> {
        let priority = if source == "chat" {
            "NULL"
        } else {
            "'playground'"
        };
        self.run(&format!(
            "INSERT INTO gateway_usage (id, user_id, priority, model, outcome, granted_completion_tokens,
                                        prompt_tokens, completion_tokens, queue_wait_ms, duration_ms,
                                        created_at, updated_at, kind, source)
             VALUES ('{}', '{user}', {priority}, '{model}', '{outcome}', 256, 100, 50, 0, {duration_ms},
                     '{at}', '{at}', 'chat', '{source}')",
            Uuid::now_v7()
        ))
        .await
    }
}

struct Campus {
    asha: Uuid,
    cohort: Uuid,
}

async fn campus(board: &Board) -> Result<Campus, Box<dyn Error>> {
    let asha = board.person("Asha", "student").await?;
    let bhanu = board.person("Bhanu", "student").await?;
    let chitra = board.person("Chitra", "researcher").await?;
    let dev = board.person("Dev", "faculty").await?;
    let cohort = Uuid::now_v7();
    let lab = Uuid::now_v7();
    board
        .run(&format!(
            "INSERT INTO people_cohorts (id, name, programme, year_of_study)
             VALUES ('{cohort}', 'BTech CSE 2026', 'CSE', 1);
             INSERT INTO people_enrolments (id, cohort_id, roll_number, display_name, email) VALUES
                 (gen_random_uuid(), '{cohort}', 'R1', 'Asha', 'asha@reva.edu.in'),
                 (gen_random_uuid(), '{cohort}', 'R2', 'Bhanu', 'bhanu@reva.edu.in');
             INSERT INTO role_assignments (id, user_id, role_id, scope, scope_id, source)
             SELECT gen_random_uuid(), '{dev}', roles.id, 'batch', '{cohort}', 'admin'
             FROM roles WHERE key = 'batch_teacher';
             INSERT INTO labs_labs (id, slug, title, summary, created_by, created_at, updated_at)
             VALUES ('{lab}', 'intro-tensors', 'Intro to tensors', '', '{dev}',
                     '2026-11-30T03:00:00Z', '2026-11-30T03:00:00Z');
             INSERT INTO gateway_lab_tokens (id, token_hash, user_id, lab_id, expires_at, revoked_at, created_at) VALUES
                 (gen_random_uuid(), sha256('a'), '{asha}', 'intro-tensors', '2026-11-30T08:00:00Z',
                  '2026-11-30T07:00:00Z', '2026-11-30T06:00:00Z'),
                 (gen_random_uuid(), sha256('b'), '{bhanu}', 'intro-tensors', '2026-12-01T07:00:00Z',
                  NULL, '2026-12-01T05:00:00Z');
             INSERT INTO notebooks_versions (id, lab_id, student_id, kind, file_name, blob_key, bytes, digest, created_at)
             VALUES (gen_random_uuid(), '{lab}', '{asha}', 'submitted', 'lab.ipynb', 'blob-asha', 10,
                     repeat('a', 64), '2026-12-01T04:00:00Z');
             INSERT INTO auth_sign_ins (user_id, signed_in_at)
             VALUES ('{asha}', '2026-11-30T05:00:00Z');
             INSERT INTO booking_slices (id, node, gpu_index, mig_instance, size_gb, pool, resource, purpose,
                                         bookable, in_service, created_at, updated_at)
             VALUES ('W2G0', 'worker-2', 0, NULL, 96, 'researcher', 'nvidia.com/gpu', 'research', true, true,
                     now(), now());
             INSERT INTO booking_bookings (id, user_id, pool, state, slice_id, starts_at, ends_at, checked_in_at,
                                           session_started_at, ended_at, minutes_held, created_at, updated_at)
             VALUES (gen_random_uuid(), '{chitra}', 'researcher', 'completed', 'W2G0', '2026-11-30T04:30:00Z',
                     '2026-11-30T07:30:00Z', '2026-11-30T04:30:00Z', '2026-11-30T04:30:00Z',
                     '2026-11-30T06:30:00Z', 120, '2026-11-30T03:00:00Z', '2026-11-30T06:30:00Z');
             INSERT INTO finetune_runs (id, owner_id, booking_id, name, template, base_model, dataset, lora_rank,
                                        epochs, namespace, job_spec, state, started_at, finished_at, reserved_mib,
                                        class_slice, admitted_at)
             VALUES (gen_random_uuid(), '{chitra}', NULL, 'run', 'lora', 'llama', 'set', 8, 1, 'reva-finetune',
                     '{{\"spec\":{{\"template\":{{\"spec\":{{\"containers\":[{{\"resources\":{{\"limits\":{{\"nvidia.com/mig-1g.24gb\":\"1\"}}}}}}]}}}}}}}}',
                     'succeeded', '2026-11-30T05:00:00Z', '2026-11-30T06:00:00Z', 4096, 0,
                     '2026-11-30T05:30:00Z');"
        ))
        .await?;
    for (duration, outcome, at) in [
        (200, "completed", "2026-11-30T06:10:00Z"),
        (400, "completed", "2026-11-30T06:20:00Z"),
        (900, "failed", "2026-11-30T06:30:00Z"),
    ] {
        board
            .chat(asha, STUDENT_MODEL, "chat", outcome, duration, at)
            .await?;
    }
    board
        .chat(
            bhanu,
            STUDENT_MODEL,
            "chat",
            "completed",
            300,
            "2026-12-01T05:10:00Z",
        )
        .await?;
    for at in ["2026-11-30T10:00:00Z", "2026-12-01T03:00:00Z"] {
        board
            .chat(chitra, RESEARCH_MODEL, "playground", "completed", 2_500, at)
            .await?;
    }
    Ok(Campus { asha, cohort })
}

fn names(rows: &Value) -> Vec<Value> {
    rows.as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| row["person"]["name"].clone())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn the_rollups_count_each_role_s_use_by_india_day() -> TestResult {
    let board = board().await?;
    let campus = campus(&board).await?;
    board.refresh().await?;

    let overview = board
        .get(&format!("/api/insights/overview?{RANGE}&role=student"))
        .await?;
    assert_eq!(
        overview["totals"],
        json!({ "active_users": 2, "new_users": 2, "sessions": 1, "gpu_hours": 0.0,
                "chat_turns": 4, "requests": 4 })
    );
    assert_eq!(overview["series"][0]["day"], "2026-11-30");
    assert_eq!(overview["series"][0]["active"], 1);
    assert_eq!(overview["series"][1]["active"], 2);
    assert_eq!(overview["series"][1]["weekly_active"], 2);

    let by_cohort = board
        .get(&format!(
            "/api/insights/overview?{RANGE}&cohort={}&department=CSE",
            campus.cohort
        ))
        .await?;
    assert_eq!(by_cohort["totals"]["active_users"], 3);

    let chatters = board
        .get(&format!("/api/insights/top-users?{RANGE}&by=chat_turns"))
        .await?;
    assert_eq!(names(&chatters["rows"]), [json!("Asha"), json!("Bhanu")]);
    assert_eq!(chatters["rows"][0]["chat_turns"], 3);
    let gpu = board
        .get(&format!("/api/insights/top-users?{RANGE}&by=gpu_hours"))
        .await?;
    assert_eq!(names(&gpu["rows"]), [json!("Chitra")]);
    assert_eq!(gpu["rows"][0]["gpu_hours"], 2.5);
    assert_eq!(gpu["rows"][0]["finetune_runs"], 1);

    let students = board
        .get(&format!("/api/insights/students?{RANGE}"))
        .await?;
    assert_eq!(
        students["totals"],
        json!({ "starts": 2, "completions": 1, "students_started": 2, "students_completed": 1,
                "task_minutes": 180.0 })
    );
    assert_eq!(students["labs"][0]["title"], "Intro to tensors");
    assert_eq!(students["labs"][0]["students"], 2);
    assert_eq!(students["labs"][0]["abandoned"], 1);
    assert_eq!(students["teaching"]["tutor_turns"], 4);
    assert_eq!(
        students["chat_by_department"],
        json!([{ "department": "CSE", "chat_turns": 4, "people": 2 }])
    );

    let faculty = board.get(&format!("/api/insights/faculty?{RANGE}")).await?;
    assert_eq!(names(&faculty["rows"]), [json!("Dev")]);
    assert_eq!(faculty["rows"][0]["labs_authored"], 1);
    assert_eq!(faculty["classes"][0]["cohort"], "BTech CSE 2026");
    assert_eq!(faculty["classes"][0]["enrolled"], 2);
    assert_eq!(faculty["classes"][0]["active"], 2);
    assert_eq!(faculty["classes"][0]["lab_completions"], 1);

    let researchers = board
        .get(&format!("/api/insights/researchers?{RANGE}"))
        .await?;
    assert_eq!(names(&researchers["rows"]), [json!("Chitra")]);
    assert_eq!(researchers["rows"][0]["bookings"], 1);
    assert_eq!(researchers["rows"][0]["finetune_succeeded"], 1);
    assert_eq!(researchers["models"][0]["model"], RESEARCH_MODEL);
    assert_eq!(researchers["models"][0]["requests"], 2);

    let ai = board
        .get(&format!("/api/insights/ai?{RANGE}&model={STUDENT_MODEL}"))
        .await?;
    assert_eq!(ai["models"].as_array().map(Vec::len), Some(1));
    assert_eq!(ai["models"][0]["requests"], 4);
    assert_eq!(ai["models"][0]["errors"], 1);
    assert_eq!(ai["models"][0]["error_rate"], 0.25);
    assert_eq!(ai["models"][0]["p50_ms"], 375.0);
    assert_eq!(
        ai["peak_hours"],
        json!([
            { "weekday": 1, "hour": 11, "requests": 2 },
            { "weekday": 1, "hour": 12, "requests": 1 },
            { "weekday": 2, "hour": 10, "requests": 1 },
        ])
    );

    let filters = board.get("/api/insights/filters").await?;
    assert_eq!(filters["departments"], json!(["CSE"]));
    assert_eq!(filters["models"], json!([STUDENT_MODEL, RESEARCH_MODEL]));
    assert_ne!(filters["refreshed_at"], Value::Null);
    assert_eq!(filters["names_shown"], true);
    Ok(())
}

#[tokio::test]
async fn a_second_refresh_replaces_the_recent_days_instead_of_adding_to_them() -> TestResult {
    let board = board().await?;
    let campus = campus(&board).await?;
    board.refresh().await?;
    board
        .chat(
            campus.asha,
            STUDENT_MODEL,
            "chat",
            "completed",
            100,
            "2026-12-01T06:00:00Z",
        )
        .await?;
    board.host.clock.advance(time::Duration::minutes(15));
    board.refresh().await?;

    let chatters = board
        .get(&format!(
            "/api/insights/top-users?{RANGE}&by=chat_turns&role=student"
        ))
        .await?;

    assert_eq!(chatters["rows"][0]["chat_turns"], 4);
    assert_eq!(chatters["rows"][1]["chat_turns"], 1);
    Ok(())
}

#[tokio::test]
async fn management_sees_pseudonyms_and_only_insights_viewers_get_in() -> TestResult {
    let board = board().await?;
    campus(&board).await?;
    let manager = board.host.sign_in(Researcher).await?;
    board
        .run(
            "UPDATE role_assignments SET role_id = (SELECT id FROM roles WHERE key = 'management')
             WHERE user_id = (SELECT user_id FROM local_accounts WHERE username = 'fixture.researcher')",
        )
        .await?;
    let faculty = board.host.sign_in(Faculty).await?;
    board.refresh().await?;

    let hidden = board
        .get_as(
            &manager,
            &format!("/api/insights/top-users?{RANGE}&by=chat_turns"),
        )
        .await?;
    assert_eq!(names(&hidden["rows"]), [Value::Null, Value::Null]);
    assert_eq!(hidden["rows"][0]["person"]["email"], Value::Null);
    assert!(
        hidden["rows"][0]["person"]["key"]
            .as_str()
            .is_some_and(|key| key.starts_with("P-"))
    );
    assert!(!hidden.to_string().contains("Asha"));
    assert_eq!(
        board.get_as(&manager, "/api/insights/filters").await?["names_shown"],
        false
    );

    for path in [
        "/api/insights/filters",
        "/api/insights/overview",
        "/api/insights/top-users",
        "/api/insights/students",
        "/api/insights/faculty",
        "/api/insights/researchers",
        "/api/insights/ai",
        "/api/insights/summaries",
    ] {
        let refused = board
            .host
            .send_as(&faculty, Method::GET, path, None)
            .await?;
        let allowed = board
            .host
            .send_as(&manager, Method::GET, path, None)
            .await?;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{path}");
        assert_eq!(allowed.status, StatusCode::OK, "{path}: {}", allowed.text);
    }

    let holders = |permission: &'static str| {
        sqlx::query_scalar::<_, String>(
            "SELECT roles.key FROM role_permissions JOIN roles ON roles.id = role_permissions.role_id
             WHERE permission = $1 ORDER BY roles.key",
        )
        .bind(permission)
        .fetch_all(board.pool())
    };
    assert_eq!(holders("insights.view").await?, ["admin", "management"]);
    assert_eq!(holders("insights.view_people").await?, ["admin"]);
    Ok(())
}

#[tokio::test]
async fn a_bad_filter_is_refused_with_a_reason() -> TestResult {
    let board = board().await?;

    for path in [
        "/api/insights/overview?from=2026-12-01&to=2026-11-01",
        "/api/insights/overview?role=dean",
        "/api/insights/students?cohort=not-a-batch",
    ] {
        let answer = board
            .host
            .send_as(&board.admin, Method::GET, path, None)
            .await?;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{path}");
        assert_eq!(answer.json()?["code"], "invalid_insights_filter", "{path}");
    }
    Ok(())
}

#[tokio::test]
async fn the_weekly_summary_is_written_by_the_researcher_model_from_figures() -> TestResult {
    let board = board().await?;
    let campus = campus(&board).await?;
    board
        .chat(
            campus.asha,
            STUDENT_MODEL,
            "chat",
            "completed",
            300,
            "2026-11-25T06:00:00Z",
        )
        .await?;
    board.refresh().await?;

    let summaries = board.get("/api/insights/summaries").await?;

    assert_eq!(summaries["summaries"][0]["week"], "2026-11-23");
    assert_eq!(summaries["summaries"][0]["model"], RESEARCH_MODEL);
    assert_eq!(summaries["summaries"][0]["text"], "- Chat use rose.");
    let figures: Value = sqlx::query_scalar("SELECT figures FROM insights_summaries")
        .fetch_one(board.pool())
        .await?;
    assert_eq!(figures["this_week"]["chat_turns"], 1);
    assert!(!figures.to_string().contains("Asha"));
    assert!(!figures.to_string().contains("@reva.edu.in"));
    Ok(())
}

#[tokio::test]
async fn a_manager_can_ask_for_each_weekly_summary_by_email() -> TestResult {
    let board = board().await?;

    let before = board.get("/api/insights/summary-mail").await?;
    let saved = board
        .host
        .send_as(
            &board.admin,
            Method::PUT,
            "/api/insights/summary-mail",
            Some(&json!({ "subscribed": true })),
        )
        .await?;
    let after = board.get("/api/insights/summary-mail").await?;
    let subscribers: i64 = sqlx::query_scalar("SELECT count(*) FROM insights_summary_subscribers")
        .fetch_one(board.pool())
        .await?;

    assert_eq!(before, json!({ "subscribed": false }));
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
    assert_eq!(after, json!({ "subscribed": true }));
    assert_eq!(subscribers, 1);
    Ok(())
}

#[tokio::test]
async fn a_sign_in_still_counts_after_its_session_ends() -> TestResult {
    let board = board().await?;
    let signed_in: i64 = sqlx::query_scalar("SELECT count(*) FROM auth_sign_ins")
        .fetch_one(board.pool())
        .await?;
    board.run("DELETE FROM sessions").await?;
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM insights_src_signins('2000-01-01')")
        .fetch_one(board.pool())
        .await?;
    assert_eq!(signed_in, 1);
    assert_eq!(kept, 1);
    Ok(())
}
