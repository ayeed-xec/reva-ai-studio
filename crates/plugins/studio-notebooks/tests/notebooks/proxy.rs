use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::ws::{Message, WebSocketUpgrade};
use axum::extract::{Path, Request};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use futures::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{self, Message as Frame};
use url::Url;

use crate::support::{Failure, NOTEBOOK_HOST, Reply, Studio, TRANSFORMERS, TestResult, studio};

const KERNEL_PROTOCOL: &str = "v1.kernel.websocket.jupyter.org";

#[derive(Clone, Default)]
struct Seen(Arc<Mutex<Vec<(String, String)>>>, Arc<Mutex<Vec<String>>>);

impl Seen {
    fn record(&self, path: String, token: String, headers: &HeaderMap) {
        if let Ok(mut seen) = self.0.lock() {
            seen.push((path, token));
        }
        if let Ok(mut sent) = self.1.lock() {
            sent.extend(
                headers
                    .iter()
                    .filter(|(name, _)| *name == header::COOKIE || *name == header::AUTHORIZATION)
                    .map(|(name, value)| format!("{name}: {}", value.to_str().unwrap_or_default())),
            );
        }
    }

    fn credentials(&self) -> Vec<String> {
        self.1.lock().map(|sent| sent.clone()).unwrap_or_default()
    }

    fn all(&self) -> Vec<(String, String)> {
        self.0.lock().map(|seen| seen.clone()).unwrap_or_default()
    }
}

fn token_of(headers: &HeaderMap) -> String {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("token "))
        .unwrap_or_default()
        .to_owned()
}

async fn notebook_server(
    seen: axum::Extension<Seen>,
    Path((name, rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    let token = token_of(request.headers());
    seen.record(
        request.uri().path().to_owned(),
        token.clone(),
        request.headers(),
    );
    let leak = [("x-hub-token", token.clone())];
    match rest.as_str() {
        "redirect" => (
            StatusCode::FOUND,
            [
                (
                    header::LOCATION,
                    format!("/jupyter/user/{name}/lab?token={token}"),
                ),
                (
                    header::SET_COOKIE,
                    format!("jupyterhub-session-id={token}; Path=/"),
                ),
            ],
            leak,
        )
            .into_response(),
        "api/kernels/k1/channels" => {
            let (mut parts, _) = request.into_parts();
            let Ok(upgrade) =
                <WebSocketUpgrade as axum::extract::FromRequestParts<()>>::from_request_parts(
                    &mut parts,
                    &(),
                )
                .await
            else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            let mut response =
                upgrade
                    .protocols([KERNEL_PROTOCOL])
                    .on_upgrade(|mut socket| async move {
                        while let Some(Ok(Message::Text(text))) = socket.recv().await {
                            let echo = format!("echo {}", text.as_str());
                            if socket.send(Message::Text(echo.into())).await.is_err() {
                                break;
                            }
                        }
                    });
            if let Ok(value) = HeaderValue::from_str(&token) {
                response.headers_mut().insert("x-hub-token", value);
            }
            response
        }
        _ => (leak, "the student's notebook").into_response(),
    }
}

async fn fake_hub() -> Result<(Url, Seen), Failure> {
    let seen = Seen::default();
    let app = Router::new()
        .route("/jupyter/user/{name}/{*rest}", any(notebook_server))
        .layer(axum::Extension(seen.clone()));
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    tokio::spawn(async move { axum::serve(listener, app).await });
    Ok((Url::parse(&format!("http://{address}/jupyter/"))?, seen))
}

async fn proxied() -> Result<(Studio, String, Seen), Failure> {
    let (hub, seen) = fake_hub().await?;
    let studio = studio(Some(hub), true).await?;
    let started = studio
        .call(
            Method::POST,
            &format!("/api/notebooks/labs/{TRANSFORMERS}/start"),
            None,
        )
        .await?;
    if started.status != StatusCode::OK {
        return Err(format!("the server lab did not start: {}", started.text).into());
    }
    let own = format!("/api/notebooks/jupyter/user/{}", studio.hub_user()?);
    Ok((studio, own, seen))
}

async fn on_notebook_host(studio: &Studio, path: &str) -> Result<Reply, Failure> {
    studio
        .call_with(Method::GET, path, None, &[("host", NOTEBOOK_HOST)])
        .await
}

fn leaks(headers: &HeaderMap, token: &str) -> Vec<String> {
    headers
        .iter()
        .filter(|(_, value)| value.to_str().is_ok_and(|text| text.contains(token)))
        .map(|(name, _)| name.to_string())
        .collect()
}

#[tokio::test]
async fn adds_the_hub_token_on_the_way_in_and_never_returns_it() -> TestResult {
    let (studio, own, seen) = proxied().await?;

    let reply = on_notebook_host(&studio, &format!("{own}/lab?reset")).await?;

    let [(path, token)] = seen
        .all()
        .try_into()
        .map_err(|_| "expected one upstream call")?;
    assert_eq!(path, format!("/jupyter/user/{}/lab", studio.hub_user()?));
    assert!(token.len() > 8, "the hub received no token");
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.text, "the student's notebook");
    assert_eq!(leaks(&reply.headers, &token), Vec::<String>::new());
    Ok(())
}

#[tokio::test]
async fn keeps_the_hub_token_and_cookies_out_of_redirects() -> TestResult {
    let (studio, own, seen) = proxied().await?;

    let reply = on_notebook_host(&studio, &format!("{own}/redirect")).await?;

    let token = seen
        .all()
        .pop()
        .map(|(_, token)| token)
        .ok_or("no upstream call")?;
    assert_eq!(reply.status, StatusCode::FOUND);
    assert_eq!(leaks(&reply.headers, &token), Vec::<String>::new());
    assert_eq!(reply.headers.get(header::SET_COOKIE), None);
    Ok(())
}

#[tokio::test]
async fn relays_kernel_sockets_without_handing_out_the_hub_token() -> TestResult {
    let (studio, own, seen) = proxied().await?;
    let address = studio.serve().await?;
    let mut request = format!("ws://{address}{own}/api/kernels/k1/channels?session_id=s1")
        .into_client_request()?;
    request.headers_mut().insert(
        "sec-websocket-protocol",
        HeaderValue::from_static(KERNEL_PROTOCOL),
    );
    request
        .headers_mut()
        .insert("host", HeaderValue::from_static(NOTEBOOK_HOST));
    request.headers_mut().insert(
        "cookie",
        HeaderValue::from_static("__Host-studio_session=the-students-session"),
    );

    let (mut socket, reply) = connect_async(request).await?;
    socket.send(Frame::text("execute_request")).await?;
    let answer = socket.next().await.ok_or("the kernel socket closed")??;

    let token = seen
        .all()
        .pop()
        .map(|(_, token)| token)
        .ok_or("no upstream call")?;
    assert!(token.len() > 8, "the hub received no token");
    assert_eq!(
        reply
            .headers()
            .get("sec-websocket-protocol")
            .and_then(|value| value.to_str().ok()),
        Some(KERNEL_PROTOCOL)
    );
    let leaked: Vec<&str> = reply
        .headers()
        .iter()
        .filter(|(_, value)| value.to_str().is_ok_and(|text| text.contains(&token)))
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(leaked, Vec::<&str>::new());
    assert_eq!(answer, tungstenite::Message::text("echo execute_request"));
    assert_eq!(
        seen.credentials(),
        [format!("authorization: token {token}")]
    );
    Ok(())
}

#[tokio::test]
async fn never_forwards_the_studio_session_or_the_callers_authorization() -> TestResult {
    let (studio, own, seen) = proxied().await?;

    studio
        .call_with(
            Method::POST,
            &format!("{own}/api/contents/work.ipynb"),
            None,
            &[
                ("host", NOTEBOOK_HOST),
                ("cookie", "__Host-studio_session=the-students-session"),
                ("authorization", "Bearer studio-lab-copied-token"),
            ],
        )
        .await?;

    let token = seen
        .all()
        .pop()
        .map(|(_, token)| token)
        .ok_or("no upstream call")?;
    assert_eq!(
        seen.credentials(),
        [format!("authorization: token {token}")]
    );
    Ok(())
}

#[tokio::test]
async fn serves_notebook_servers_only_on_their_own_host() -> TestResult {
    let (studio, own, seen) = proxied().await?;

    let on_studio = studio
        .call_with(
            Method::GET,
            &format!("{own}/lab"),
            None,
            &[("host", "studio.test")],
        )
        .await?;
    let without_host = studio
        .call(Method::GET, &format!("{own}/lab"), None)
        .await?;

    assert_eq!(on_studio.status, StatusCode::NOT_FOUND);
    assert_eq!(without_host.status, StatusCode::NOT_FOUND);
    assert_eq!(seen.all(), Vec::new());
    Ok(())
}

#[tokio::test]
async fn refuses_paths_outside_the_callers_own_notebook_server() -> TestResult {
    let (studio, own, seen) = proxied().await?;
    let user = studio.hub_user()?;
    let refused = [
        "/api/notebooks/jupyter/user/someone-else/lab".to_owned(),
        "/api/notebooks/jupyter/hub/api/users".to_owned(),
        format!("/api/notebooks/jupyter/user/{user}x/lab"),
        format!("{own}/../someone-else/lab"),
        format!("{own}/lab/../../someone-else/lab"),
        format!("{own}/%2e%2e/someone-else/lab"),
        format!("{own}/%2E%2E%2Fsomeone-else/lab"),
        format!("{own}/..%2Fsomeone-else/lab"),
        format!("{own}/%252e%252e/someone-else/lab"),
        format!("{own}/lab%5C..%5C..%5Chub"),
        own.clone(),
    ];

    for path in &refused {
        let reply = on_notebook_host(&studio, path).await?;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{path}");
    }
    assert_eq!(seen.all(), Vec::new());
    Ok(())
}

#[tokio::test]
async fn stopping_the_server_leaves_nothing_running() -> TestResult {
    let (studio, own, _) = proxied().await?;
    on_notebook_host(&studio, &format!("{own}/lab")).await?;

    let stop = studio
        .call(
            Method::POST,
            &format!("/api/notebooks/labs/{TRANSFORMERS}/stop"),
            None,
        )
        .await?;
    let page = studio
        .call(
            Method::GET,
            &format!("/api/notebooks/labs/{TRANSFORMERS}"),
            None,
        )
        .await?
        .json()?;

    assert_eq!(stop.status, StatusCode::NO_CONTENT);
    assert_eq!(studio.hub.running_spec(&studio.hub_user()?), None);
    assert_eq!(page["server"], "stopped");
    Ok(())
}
