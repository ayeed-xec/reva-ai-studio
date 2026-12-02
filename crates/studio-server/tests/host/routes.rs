use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_plugin::Permission;
use studio_sample::Sample;

use crate::support::{TestResult, caller, host};

const METHODS: [Method; 5] = [
    Method::GET,
    Method::POST,
    Method::PUT,
    Method::PATCH,
    Method::DELETE,
];

fn concrete(path: &str) -> String {
    path.split('/')
        .map(|segment| {
            if segment.starts_with('{') {
                "1"
            } else {
                segment
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[tokio::test]
async fn every_mounted_route_refuses_a_caller_without_its_permission() -> TestResult {
    let host = host(vec![Box::new(Sample)]).await?;
    let mut mounted: Vec<(String, Permission)> = host
        .registry
        .routes()
        .flat_map(|(id, routes)| {
            routes
                .iter()
                .map(|route| {
                    (
                        format!("/api/{id}{}", concrete(route.path())),
                        route.permission(),
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect();
    mounted.push(("/api/shell/nav".to_owned(), Permission::SHELL_NAVIGATE));

    for (path, permission) in mounted {
        let mut refused = false;
        for method in METHODS {
            let answer = host
                .send(method.clone(), &path, Some(caller(&[])), Some(&json!({})))
                .await?;
            assert!(
                matches!(
                    answer.status,
                    StatusCode::FORBIDDEN | StatusCode::METHOD_NOT_ALLOWED
                ),
                "{method} {path} answered {} to a caller without {permission}",
                answer.status
            );
            refused |= answer.status == StatusCode::FORBIDDEN;
        }
        assert!(refused, "{path} never asked for {permission}");
    }
    Ok(())
}
