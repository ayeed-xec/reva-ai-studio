use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use url::Url;

use super::{TOKEN, TestResult, fixture};

pub const API_PATH: &str = "/k8s/clusters/local";
const JOB_NAME: &str = "batch.kubernetes.io/job-name";
const CREATED_AT: &str = "2026-12-02T09:00:00Z";
const DELETED_AT: &str = "2026-12-02T09:05:00Z";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Pod,
    Job,
}

struct Refusal {
    method: Method,
    path: String,
    status: StatusCode,
    body: Value,
}

struct Cluster {
    nodes: Value,
    all_pods: Value,
    unauthorized: Value,
    objects: BTreeMap<(Kind, String, String), Value>,
    refusals: Vec<Refusal>,
    calls: usize,
    created: u32,
}

type Shared = Arc<Mutex<Cluster>>;

pub struct FakeKubernetes {
    pub base: Url,
    state: Shared,
}

impl FakeKubernetes {
    pub async fn start() -> TestResult<Self> {
        let listener = TcpListener::bind("localhost:0").await?;
        let base = Url::parse(&format!(
            "http://localhost:{}",
            listener.local_addr()?.port()
        ))?;
        let state = Arc::new(Mutex::new(Cluster {
            nodes: fixture("nodes.json")?,
            all_pods: fixture("pods.json")?,
            unauthorized: fixture("rancher-unauthorized.json")?,
            objects: BTreeMap::new(),
            refusals: Vec::new(),
            calls: 0,
            created: 0,
        }));
        let app = Router::new().fallback(serve).with_state(Arc::clone(&state));
        tokio::spawn(async move { axum::serve(listener, app).await });
        Ok(Self { base, state })
    }

    pub fn insert(&self, kind: Kind, object: Value) {
        let key = key(kind, &object);
        lock(&self.state).objects.insert(key, object);
    }

    pub fn object(&self, kind: Kind, namespace: &str, name: &str) -> Option<Value> {
        lock(&self.state)
            .objects
            .get(&(kind, namespace.to_owned(), name.to_owned()))
            .cloned()
    }

    pub fn pods_of_job(&self, namespace: &str, job: &str) -> Vec<Value> {
        lock(&self.state)
            .objects
            .iter()
            .filter(|((kind, space, _), pod)| {
                *kind == Kind::Pod
                    && space == namespace
                    && pod["metadata"]["labels"][JOB_NAME] == job
            })
            .map(|(_, pod)| pod.clone())
            .collect()
    }

    pub fn start_job(&self, namespace: &str, job: &str, node: &str) {
        let mut cluster = lock(&self.state);
        for ((kind, space, _), object) in &mut cluster.objects {
            if *kind == Kind::Pod
                && space == namespace
                && object["metadata"]["labels"][JOB_NAME] == job
            {
                object["spec"]["nodeName"] = json!(node);
                object["status"]["phase"] = json!("Running");
            }
        }
        if let Some(object) =
            cluster
                .objects
                .get_mut(&(Kind::Job, namespace.to_owned(), job.to_owned()))
        {
            object["status"]["ready"] = json!(1);
        }
    }

    pub fn refuse(&self, method: Method, path: &str, status: StatusCode, body: Value) {
        lock(&self.state).refusals.push(Refusal {
            method,
            path: path.to_owned(),
            status,
            body,
        });
    }

    pub fn calls(&self) -> usize {
        lock(&self.state).calls
    }
}

fn lock(state: &Shared) -> MutexGuard<'_, Cluster> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn key(kind: Kind, object: &Value) -> (Kind, String, String) {
    let text = |field: &str| {
        object["metadata"][field]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    (kind, text("namespace"), text("name"))
}

async fn serve(
    State(state): State<Shared>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let query = parameters(uri.query());
    let path = uri
        .path()
        .strip_prefix(API_PATH)
        .unwrap_or_default()
        .to_owned();
    let mut cluster = lock(&state);
    cluster.calls += 1;
    let bearer = headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok());
    if bearer != Some(format!("Bearer {TOKEN}").as_str()) {
        return (StatusCode::UNAUTHORIZED, Json(cluster.unauthorized.clone())).into_response();
    }
    if let Some(refusal) = cluster
        .refusals
        .iter()
        .find(|refusal| refusal.method == method && refusal.path == path)
    {
        return (refusal.status, Json(refusal.body.clone())).into_response();
    }
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    match segments.as_slice() {
        ["api", "v1", "nodes"] if method == Method::GET => ok(cluster.nodes.clone()),
        ["api", "v1", "pods"] if method == Method::GET => ok(active_pods(
            &cluster.all_pods,
            query.get("fieldSelector").map_or("", String::as_str),
        )),
        ["api", "v1", "namespaces", namespace, "pods", rest @ ..] => {
            cluster.namespaced(Kind::Pod, namespace, rest, &method, &query, body)
        }
        [
            "apis",
            "batch",
            "v1",
            "namespaces",
            namespace,
            "jobs",
            rest @ ..,
        ] => cluster.namespaced(Kind::Job, namespace, rest, &method, &query, body),
        _ => status(
            StatusCode::NOT_FOUND,
            "NotFound",
            "the server could not find the requested resource",
        ),
    }
}

impl Cluster {
    fn namespaced(
        &mut self,
        kind: Kind,
        namespace: &str,
        rest: &[&str],
        method: &Method,
        query: &BTreeMap<String, String>,
        body: Value,
    ) -> Response {
        match (rest, method) {
            ([], &Method::GET) => {
                let selector = query.get("labelSelector").map_or("", String::as_str);
                let mut items: Vec<Value> = self
                    .objects
                    .iter()
                    .filter(|((held, space, _), object)| {
                        *held == kind && space == namespace && matches(object, selector)
                    })
                    .map(|(_, object)| object.clone())
                    .collect();
                if let Some(fields) = query.get("fieldSelector")
                    && kind == Kind::Pod
                {
                    let running = active_pods(&self.all_pods, fields);
                    items.extend(
                        running["items"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|pod| pod["metadata"]["namespace"] == namespace)
                            .cloned(),
                    );
                }
                ok(json!({ "kind": "List", "apiVersion": "v1", "metadata": {}, "items": items }))
            }
            ([], &Method::POST) => self.create(kind, namespace, body),
            ([name], &Method::GET) => self
                .objects
                .get(&(kind, namespace.to_owned(), (*name).to_owned()))
                .map_or_else(|| not_found(name), |object| ok(object.clone())),
            ([name], &Method::DELETE) => self.delete(kind, namespace, name, &body),
            _ => status(
                StatusCode::METHOD_NOT_ALLOWED,
                "MethodNotAllowed",
                "the fake does not serve this request",
            ),
        }
    }

    fn create(&mut self, kind: Kind, namespace: &str, mut object: Value) -> Response {
        let name = object["metadata"]["name"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        if self
            .objects
            .contains_key(&(kind, namespace.to_owned(), name.clone()))
        {
            return status(
                StatusCode::CONFLICT,
                "AlreadyExists",
                &format!("\"{name}\" already exists"),
            );
        }
        let uid = self.stamp(&mut object, namespace);
        match kind {
            Kind::Pod => object["status"] = json!({ "phase": "Pending" }),
            Kind::Job => {
                object["status"] = json!({ "active": 1, "ready": 0 });
                let pod = self.job_pod(namespace, &name, &uid, &object);
                self.objects.insert(key(Kind::Pod, &pod), pod);
            }
        }
        self.objects.insert(key(kind, &object), object.clone());
        (StatusCode::CREATED, Json(object)).into_response()
    }

    fn job_pod(&mut self, namespace: &str, job: &str, job_uid: &str, object: &Value) -> Value {
        let mut pod = json!({
            "apiVersion": "v1",
            "kind": "Pod",
            "metadata": {
                "name": format!("{job}-x7k2p"),
                "labels": object["spec"]["template"]["metadata"]["labels"].clone(),
                "ownerReferences": [{
                    "apiVersion": "batch/v1",
                    "kind": "Job",
                    "name": job,
                    "uid": job_uid,
                    "controller": true
                }]
            },
            "spec": object["spec"]["template"]["spec"].clone(),
            "status": { "phase": "Pending" }
        });
        pod["metadata"]["labels"][JOB_NAME] = json!(job);
        pod["metadata"]["labels"]["batch.kubernetes.io/controller-uid"] = json!(job_uid);
        self.stamp(&mut pod, namespace);
        pod
    }

    fn stamp(&mut self, object: &mut Value, namespace: &str) -> String {
        self.created += 1;
        let uid = format!("00000000-0000-4000-8000-{:012}", self.created);
        object["metadata"]["namespace"] = json!(namespace);
        object["metadata"]["uid"] = json!(uid);
        object["metadata"]["creationTimestamp"] = json!(CREATED_AT);
        uid
    }

    fn delete(&mut self, kind: Kind, namespace: &str, name: &str, options: &Value) -> Response {
        let key = (kind, namespace.to_owned(), name.to_owned());
        let Some(object) = self.objects.get_mut(&key) else {
            return not_found(name);
        };
        let precondition = options["preconditions"]["uid"].as_str();
        if precondition.is_some_and(|uid| object["metadata"]["uid"] != uid) {
            return status(
                StatusCode::CONFLICT,
                "Conflict",
                "Precondition failed: UID in precondition does not match",
            );
        }
        match kind {
            Kind::Pod => {
                let grace = options["gracePeriodSeconds"].as_u64().unwrap_or(30);
                if grace == 0 {
                    self.objects.remove(&key);
                } else {
                    object["metadata"]["deletionTimestamp"] = json!(DELETED_AT);
                    object["metadata"]["deletionGracePeriodSeconds"] = json!(grace);
                }
            }
            Kind::Job => {
                self.objects.remove(&key);
                let orphan = options["propagationPolicy"] == "Orphan";
                self.objects.retain(|(held, space, _), pod| {
                    let owned = *held == Kind::Pod
                        && space == namespace
                        && pod["metadata"]["labels"][JOB_NAME] == name;
                    !owned || orphan
                });
            }
        }
        ok(json!({ "kind": "Status", "apiVersion": "v1", "status": "Success" }))
    }
}

fn active_pods(pods: &Value, field_selector: &str) -> Value {
    let excluded: Vec<&str> = field_selector
        .split(',')
        .filter_map(|term| term.strip_prefix("status.phase!="))
        .collect();
    let items: Vec<Value> = pods["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|pod| {
            !excluded
                .iter()
                .any(|phase| pod["status"]["phase"] == *phase)
        })
        .cloned()
        .collect();
    json!({ "kind": "PodList", "apiVersion": "v1", "metadata": {}, "items": items })
}

fn matches(object: &Value, selector: &str) -> bool {
    selector
        .split(',')
        .filter(|term| !term.is_empty())
        .all(|term| {
            term.split_once('=')
                .is_some_and(|(key, value)| object["metadata"]["labels"][key] == value)
        })
}

fn parameters(query: Option<&str>) -> BTreeMap<String, String> {
    url::form_urlencoded::parse(query.unwrap_or_default().as_bytes())
        .into_owned()
        .collect()
}

fn ok(body: Value) -> Response {
    (StatusCode::OK, Json(body)).into_response()
}

fn not_found(name: &str) -> Response {
    status(
        StatusCode::NOT_FOUND,
        "NotFound",
        &format!("\"{name}\" not found"),
    )
}

fn status(code: StatusCode, reason: &str, message: &str) -> Response {
    let body = json!({
        "kind": "Status",
        "apiVersion": "v1",
        "metadata": {},
        "status": "Failure",
        "message": message,
        "reason": reason,
        "code": code.as_u16()
    });
    (code, Json(body)).into_response()
}
