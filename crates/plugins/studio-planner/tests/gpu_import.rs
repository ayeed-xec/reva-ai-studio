use std::collections::HashMap;
use std::error::Error;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde_json::{Value, json};
use sqlx::PgPool;
use studio_db::TestDb;
use studio_planner::error::PlannerError;
use studio_planner::gpus::cluster::{ClusterProblem, ClusterSource, read_nodes};
use studio_planner::gpus::import::{self, ImportRequest};
use studio_planner::gpus::store as gpus;
use studio_planner::gpus::{GpuForm, GpuRole};
use studio_planner::service::{Actor, Ctx};
use studio_server::planner::PlannerDirectory;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

type TestResult = Result<(), Box<dyn Error>>;

const TOKEN: &str = "generated-test-token";

fn now() -> OffsetDateTime {
    OffsetDateTime::parse("2027-01-01T08:00:00Z", &Rfc3339).unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

fn ctx(pool: &PgPool) -> Ctx<'_> {
    Ctx {
        pool,
        directory: &PlannerDirectory,
    }
}

fn node(name: &str, gpus: Option<u32>, labels: &Value, ready: bool, cordoned: bool) -> Value {
    let resources = gpus.map_or_else(
        || json!({"cpu": "64"}),
        |count| json!({"cpu": "64", "nvidia.com/gpu": count.to_string()}),
    );
    json!({
        "metadata": {"name": name, "labels": labels},
        "spec": {"unschedulable": cordoned},
        "status": {
            "capacity": resources,
            "allocatable": resources,
            "conditions": [
                {"type": "MemoryPressure", "status": "False"},
                {"type": "Ready", "status": if ready { "True" } else { "False" }}
            ]
        }
    })
}

fn gfd(product: &str, memory_mib: u32, count: u32) -> Value {
    json!({
        "kubernetes.io/hostname": "generated",
        "nvidia.com/gpu.product": product,
        "nvidia.com/gpu.memory": memory_mib.to_string(),
        "nvidia.com/gpu.count": count.to_string(),
    })
}

fn fixture_nodes() -> Vec<Value> {
    vec![
        node("gpu-a", Some(2), &gfd("NVIDIA-L40S", 46068, 2), true, false),
        node(
            "gpu-b",
            Some(1),
            &gfd("NVIDIA-H100-NVL", 97871, 1),
            false,
            false,
        ),
        node(
            "gpu-c",
            Some(1),
            &gfd("NVIDIA-H100-NVL", 97871, 1),
            true,
            true,
        ),
        node(
            "cpu-1",
            None,
            &json!({"kubernetes.io/hostname": "cpu-1"}),
            true,
            false,
        ),
    ]
}

#[derive(Clone)]
struct Fake {
    status: StatusCode,
    pages: Arc<Vec<Vec<Value>>>,
}

async fn nodes(
    State(fake): State<Fake>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let bearer = format!("Bearer {TOKEN}");
    if headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        != Some(bearer.as_str())
    {
        return (StatusCode::UNAUTHORIZED, "{}").into_response();
    }
    if fake.status != StatusCode::OK {
        return (
            fake.status,
            axum::Json(json!({"kind": "Status", "reason": "Forbidden"})),
        )
            .into_response();
    }
    let page: usize = query
        .get("continue")
        .and_then(|text| text.parse().ok())
        .unwrap_or(0);
    let items = fake.pages.get(page).cloned().unwrap_or_default();
    let next = if page + 1 < fake.pages.len() {
        (page + 1).to_string()
    } else {
        String::new()
    };
    axum::Json(json!({
        "kind": "NodeList",
        "apiVersion": "v1",
        "metadata": {"continue": next},
        "items": items
    }))
    .into_response()
}

struct Served {
    source: ClusterSource,
    _token: TokenFile,
}

struct TokenFile(PathBuf);

impl Drop for TokenFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn token_file(token: &str) -> Result<TokenFile, std::io::Error> {
    let path = std::env::temp_dir().join(format!("planner-import-{}", Uuid::new_v4().simple()));
    std::fs::write(&path, format!("{token}\n"))?;
    Ok(TokenFile(path))
}

async fn fake_api(
    status: StatusCode,
    pages: Vec<Vec<Value>>,
    token: &str,
) -> Result<Served, Box<dyn Error>> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let app = Router::new()
        .route("/k8s/clusters/c-test/api/v1/nodes", get(nodes))
        .with_state(Fake {
            status,
            pages: Arc::new(pages),
        });
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let token = token_file(token)?;
    Ok(Served {
        source: ClusterSource::Api {
            url: format!("http://{address}/k8s/clusters/c-test"),
            token_file: token.0.clone(),
            ca_file: None,
        },
        _token: token,
    })
}

async fn admin(pool: &PgPool) -> Result<Actor, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, display_name, email) VALUES ($1, 'Generated tester', $2)")
        .bind(id)
        .bind(format!("{}@example.org", id.simple()))
        .execute(pool)
        .await?;
    Ok(Actor { id, manager: true })
}

async fn confirmed_turn(pool: &PgPool, user: Uuid, share: &str) -> Result<(), sqlx::Error> {
    let reservation = Uuid::new_v4();
    let starts = now() + Duration::days(2);
    let ends = starts + Duration::hours(1);
    sqlx::query(
        "INSERT INTO planner_reservations (id, kind, state, user_id, title, starts_at, ends_at, requested_by)
         VALUES ($1, 'personal', 'confirmed', $2, 'Generated booking', $3, $4, $2)",
    )
    .bind(reservation)
    .bind(user)
    .bind(starts)
    .bind(ends)
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO planner_turns (id, reservation_id, user_id, share_id, slot, starts_at, ends_at)
         VALUES ($1, $2, $3, $4, 0, $5, $6)",
    )
    .bind(Uuid::new_v4())
    .bind(reservation)
    .bind(user)
    .bind(share)
    .bind(starts)
    .bind(ends)
    .execute(pool)
    .await?;
    Ok(())
}

async fn audits_like(pool: &PgPool, actor: Uuid, pattern: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE plugin = 'planner' AND actor_id = $1 AND request_id LIKE $2",
    )
    .bind(actor)
    .bind(pattern)
    .fetch_one(pool)
    .await
}

fn lab_gpu(id: &str, node: &str, index: u32, memory_gb: u32) -> GpuForm {
    GpuForm {
        id: id.to_owned(),
        node: node.to_owned(),
        gpu_index: index,
        memory_gb,
        role: GpuRole::StudentLab,
        in_service: true,
        override_reason: None,
    }
}

#[tokio::test]
async fn reads_gpu_nodes_with_feature_discovery_labels() -> TestResult {
    let served = fake_api(StatusCode::OK, vec![fixture_nodes()], TOKEN).await?;
    let nodes = read_nodes(&served.source).await?;
    let summary: Vec<_> = nodes
        .iter()
        .map(|node| {
            (
                node.name.as_str(),
                node.gpu_count,
                node.memory_gb,
                node.ready,
                node.cordoned,
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            ("cpu-1", 0, None, true, false),
            ("gpu-a", 2, Some(45), true, false),
            ("gpu-b", 1, Some(96), false, false),
            ("gpu-c", 1, Some(96), true, true),
        ]
    );
    assert_eq!(nodes[1].model.as_deref(), Some("NVIDIA-L40S"));
    Ok(())
}

#[tokio::test]
async fn follows_continue_tokens() -> TestResult {
    let mut all = fixture_nodes();
    let rest = all.split_off(2);
    let served = fake_api(StatusCode::OK, vec![all, rest], TOKEN).await?;
    assert_eq!(read_nodes(&served.source).await?.len(), 4);
    Ok(())
}

#[tokio::test]
async fn refusals_say_what_to_fix() -> TestResult {
    let wrong_token = fake_api(StatusCode::OK, vec![fixture_nodes()], "not-the-token").await?;
    let forbidden = fake_api(StatusCode::FORBIDDEN, vec![], TOKEN).await?;
    let no_gpus = fake_api(
        StatusCode::OK,
        vec![vec![node("cpu-1", None, &json!({}), true, false)]],
        TOKEN,
    )
    .await?;
    let unauthorized = read_nodes(&wrong_token.source).await.err();
    assert_eq!(unauthorized, Some(ClusterProblem::Unauthorized));
    let refused = read_nodes(&forbidden.source).await.err();
    assert_eq!(refused, Some(ClusterProblem::Forbidden));
    assert!(refused.is_some_and(|problem| problem.to_string().contains("ClusterRole")));
    assert_eq!(
        read_nodes(&no_gpus.source).await.err(),
        Some(ClusterProblem::NoGpus)
    );
    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = closed.local_addr()?;
    drop(closed);
    let token = token_file(TOKEN)?;
    let unreachable = read_nodes(&ClusterSource::Api {
        url: format!("http://{address}"),
        token_file: token.0.clone(),
        ca_file: None,
    })
    .await
    .err();
    assert_eq!(
        unreachable.as_ref().map(ClusterProblem::code),
        Some("cluster_unreachable")
    );
    let missing_token = read_nodes(&ClusterSource::Api {
        url: format!("http://{address}"),
        token_file: std::env::temp_dir().join("planner-import-no-such-token"),
        ca_file: None,
    })
    .await
    .err();
    assert_eq!(
        missing_token.as_ref().map(ClusterProblem::code),
        Some("cluster_not_configured")
    );
    assert!(!format!("{unreachable:?}{missing_token:?}").contains(TOKEN));
    Ok(())
}

#[tokio::test]
async fn import_adds_unassigned_gpus_and_records_who_imported() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let admin = admin(pool).await?;
    let served = fake_api(StatusCode::OK, vec![fixture_nodes()], TOKEN).await?;
    let nodes = read_nodes(&served.source).await?;
    let inventory = gpus::list(ctx(pool), now()).await?;
    let view = import::preview("rancher", nodes.clone(), &inventory);
    let ids: Vec<_> = view.added.iter().map(|item| item.id.clone()).collect();
    assert_eq!(ids, vec!["gpu-a-g0", "gpu-a-g1", "gpu-b-g0", "gpu-c-g0"]);
    assert!(view.added.iter().all(|item| item.importable));
    assert_eq!(view.nodes_without_gpus, 1);

    let applied = import::apply(
        ctx(pool),
        admin,
        "rancher",
        nodes.clone(),
        &ImportRequest {
            add: vec!["gpu-a-g0".to_owned(), "gpu-a-g1".to_owned()],
            ..ImportRequest::default()
        },
        now(),
    )
    .await?;
    assert_eq!(applied.result.added, vec!["gpu-a-g0", "gpu-a-g1"]);
    let list = gpus::list(ctx(pool), now()).await?;
    assert_eq!(list.len(), 2);
    assert!(list.iter().all(|gpu| gpu.role == GpuRole::Unassigned
        && gpu.shares.is_empty()
        && gpu.memory_gb == 45));
    assert_eq!(
        audits_like(
            pool,
            admin.id,
            "%imported GPUs from the cluster (rancher): added gpu-a-g0, gpu-a-g1"
        )
        .await?,
        1
    );
    assert_eq!(
        audits_like(pool, admin.id, "%added GPU gpu-a-g0 as unassigned").await?,
        1
    );

    let again = import::apply(
        ctx(pool),
        admin,
        "rancher",
        nodes,
        &ImportRequest {
            add: vec!["gpu-a-g0".to_owned()],
            ..ImportRequest::default()
        },
        now(),
    )
    .await;
    assert!(matches!(again, Err(PlannerError::Conflict(_))));
    let empty = import::apply(
        ctx(pool),
        admin,
        "rancher",
        Vec::new(),
        &ImportRequest::default(),
        now(),
    )
    .await;
    assert!(matches!(empty, Err(PlannerError::Invalid(_))));
    Ok(())
}

#[tokio::test]
async fn an_unassigned_gpu_can_be_made_a_lab_gpu_later() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let admin = admin(pool).await?;
    let served = fake_api(StatusCode::OK, vec![fixture_nodes()], TOKEN).await?;
    let nodes = read_nodes(&served.source).await?;
    import::apply(
        ctx(pool),
        admin,
        "in_cluster",
        nodes,
        &ImportRequest {
            add: vec!["gpu-b-g0".to_owned()],
            ..ImportRequest::default()
        },
        now(),
    )
    .await?;
    gpus::edit(
        ctx(pool),
        admin,
        "gpu-b-g0",
        &lab_gpu("gpu-b-g0", "gpu-b", 0, 96),
        now(),
    )
    .await?;
    let assigned = gpus::one(ctx(pool), "gpu-b-g0", now()).await?;
    assert_eq!(assigned.role, GpuRole::StudentLab);
    assert_eq!(assigned.shares.len(), 4);
    assert!(
        assigned
            .shares
            .iter()
            .all(|share| share.in_service && share.memory_gb == 24)
    );
    assert_eq!(
        audits_like(
            pool,
            admin.id,
            "%made 4 shares on GPU gpu-b-g0 as the planning settings say"
        )
        .await?,
        1
    );
    let lab = gpus::regenerate(
        ctx(pool),
        admin,
        "gpu-b-g0",
        &studio_planner::gpus::ShareChange::default(),
        now(),
    )
    .await?;
    assert_eq!(lab.gpu.role, GpuRole::StudentLab);
    assert_eq!(lab.gpu.shares.len(), 4);
    Ok(())
}

#[tokio::test]
async fn memory_changes_and_missing_gpus_keep_the_booking_rules() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let admin = admin(pool).await?;
    gpus::add(
        ctx(pool),
        admin,
        &GpuForm {
            role: GpuRole::AiAnswers,
            ..lab_gpu("lab-a", "gpu-b", 0, 80)
        },
        now(),
    )
    .await?;
    gpus::add(
        ctx(pool),
        admin,
        &lab_gpu("lab-gone", "old-node", 0, 96),
        now(),
    )
    .await?;
    confirmed_turn(pool, admin.id, "lab-a-0").await?;
    confirmed_turn(pool, admin.id, "lab-gone-0").await?;
    let served = fake_api(StatusCode::OK, vec![fixture_nodes()], TOKEN).await?;
    let nodes = read_nodes(&served.source).await?;
    let view = import::preview(
        "rancher",
        nodes.clone(),
        &gpus::list(ctx(pool), now()).await?,
    );
    assert_eq!(
        view.changed
            .iter()
            .map(|item| (
                item.id.as_str(),
                item.memory_gb,
                item.cluster_memory_gb,
                item.booked_turns,
                item.ready
            ))
            .collect::<Vec<_>>(),
        vec![("lab-a", 80, 96, 1, false)]
    );
    assert_eq!(
        view.missing
            .iter()
            .map(|item| (item.id.as_str(), item.booked_turns))
            .collect::<Vec<_>>(),
        vec![("lab-gone", 1)]
    );

    let request = ImportRequest {
        update: vec!["lab-a".to_owned()],
        retire: vec!["lab-gone".to_owned()],
        ..ImportRequest::default()
    };
    let refused = import::apply(ctx(pool), admin, "rancher", nodes.clone(), &request, now()).await;
    assert!(matches!(refused, Err(PlannerError::Conflict(_))));
    assert_eq!(gpus::one(ctx(pool), "lab-a", now()).await?.memory_gb, 80);
    assert!(gpus::one(ctx(pool), "lab-gone", now()).await?.in_service);

    let applied = import::apply(
        ctx(pool),
        admin,
        "rancher",
        nodes,
        &ImportRequest {
            override_reason: Some("Node replaced by the vendor".to_owned()),
            ..request
        },
        now(),
    )
    .await?;
    assert_eq!(applied.result.updated, vec!["lab-a"]);
    assert_eq!(applied.result.retired, vec!["lab-gone"]);
    let stranded: usize = applied
        .changed
        .iter()
        .map(|changed| changed.stranded.len())
        .sum();
    assert_eq!(stranded, 2);
    assert_eq!(gpus::one(ctx(pool), "lab-a", now()).await?.memory_gb, 96);
    assert!(!gpus::one(ctx(pool), "lab-gone", now()).await?.in_service);
    assert_eq!(
        audits_like(
            pool,
            admin.id,
            "%override on GPU lab-gone over 1 confirmed turns: Node replaced by the vendor"
        )
        .await?,
        1
    );
    assert_eq!(audits_like(pool, admin.id, "%imported GPUs from the cluster (rancher): updated memory of lab-a; took lab-gone out of service").await?, 1);
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM planner_gpus")
        .fetch_one(pool)
        .await?;
    let turns: i64 =
        sqlx::query_scalar("SELECT count(*) FROM planner_turns WHERE state = 'planned'")
            .fetch_one(pool)
            .await?;
    assert_eq!((kept, turns), (2, 2));
    Ok(())
}

#[tokio::test]
async fn an_unassigned_gpu_that_cannot_hold_the_shares_keeps_its_role() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let admin = admin(pool).await?;
    let served = fake_api(StatusCode::OK, vec![fixture_nodes()], TOKEN).await?;
    let nodes = read_nodes(&served.source).await?;
    import::apply(
        ctx(pool),
        admin,
        "in_cluster",
        nodes,
        &ImportRequest {
            add: vec!["gpu-a-g0".to_owned()],
            ..ImportRequest::default()
        },
        now(),
    )
    .await?;
    let refused = gpus::edit(
        ctx(pool),
        admin,
        "gpu-a-g0",
        &lab_gpu("gpu-a-g0", "gpu-a", 0, 45),
        now(),
    )
    .await;
    assert!(matches!(refused, Err(PlannerError::Invalid(_))));
    let kept = gpus::one(ctx(pool), "gpu-a-g0", now()).await?;
    assert_eq!((kept.role, kept.shares.len()), (GpuRole::Unassigned, 0));
    let answers = gpus::edit(
        ctx(pool),
        admin,
        "gpu-a-g0",
        &GpuForm {
            role: GpuRole::AiAnswers,
            ..lab_gpu("gpu-a-g0", "gpu-a", 0, 45)
        },
        now(),
    )
    .await?;
    assert_eq!(
        answers
            .gpu
            .shares
            .iter()
            .map(|share| share.memory_gb)
            .collect::<Vec<_>>(),
        vec![45]
    );
    Ok(())
}

#[tokio::test]
async fn redirects_are_not_followed_with_the_token() -> TestResult {
    let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let counted = Arc::clone(&hits);
    let app = Router::new()
        .route(
            "/api/v1/nodes",
            get(move || async move {
                (
                    StatusCode::FOUND,
                    [("location", format!("http://{address}/elsewhere"))],
                )
            }),
        )
        .route(
            "/elsewhere",
            get(move || {
                counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                async { axum::Json(json!({"items": []})) }
            }),
        );
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let token = token_file(TOKEN)?;
    let problem = read_nodes(&ClusterSource::Api {
        url: format!("http://{address}"),
        token_file: token.0.clone(),
        ca_file: None,
    })
    .await
    .err();
    assert_eq!(
        problem.as_ref().map(ClusterProblem::code),
        Some("cluster_unexpected")
    );
    assert!(problem.is_some_and(|problem| problem.to_string().contains("redirect")));
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 0);
    Ok(())
}

#[tokio::test]
async fn a_failure_part_way_keeps_notices_and_audits_what_was_applied() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let admin = admin(pool).await?;
    gpus::add(
        ctx(pool),
        admin,
        &lab_gpu("lab-gone", "old-node", 0, 96),
        now(),
    )
    .await?;
    gpus::add(
        ctx(pool),
        admin,
        &lab_gpu("lab-broken", "old-node", 1, 96),
        now(),
    )
    .await?;
    confirmed_turn(pool, admin.id, "lab-gone-0").await?;
    sqlx::query(
        "CREATE FUNCTION planner_test_refuse() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN RAISE EXCEPTION 'generated failure'; END $$",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TRIGGER planner_test_refuse BEFORE UPDATE ON planner_gpus
         FOR EACH ROW WHEN (OLD.id = 'lab-broken') EXECUTE FUNCTION planner_test_refuse()",
    )
    .execute(pool)
    .await?;
    let served = fake_api(StatusCode::OK, vec![fixture_nodes()], TOKEN).await?;
    let nodes = read_nodes(&served.source).await?;
    let applied = import::apply(
        ctx(pool),
        admin,
        "rancher",
        nodes,
        &ImportRequest {
            add: vec!["gpu-a-g0".to_owned()],
            retire: vec!["lab-gone".to_owned(), "lab-broken".to_owned()],
            override_reason: Some("Old node removed".to_owned()),
            ..ImportRequest::default()
        },
        now(),
    )
    .await?;
    assert!(applied.failure.is_some());
    assert_eq!(applied.result.added, vec!["gpu-a-g0"]);
    assert_eq!(applied.result.retired, vec!["lab-gone"]);
    let stranded: usize = applied
        .changed
        .iter()
        .map(|changed| changed.stranded.len())
        .sum();
    assert_eq!(stranded, 1);
    assert!(gpus::one(ctx(pool), "lab-broken", now()).await?.in_service);
    assert_eq!(
        audits_like(
            pool,
            admin.id,
            "%imported GPUs from the cluster (rancher): added gpu-a-g0; took lab-gone out of service; stopped at lab-broken:%"
        )
        .await?,
        1
    );
    Ok(())
}
