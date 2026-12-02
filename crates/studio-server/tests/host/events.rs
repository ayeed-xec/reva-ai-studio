use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::json;
use studio_plugin::events::SampleSignalled;
use studio_plugin::{Permission, Plugin, Routes, Subscription};
use studio_sample::{SIGNAL, Sample};
use tokio::sync::mpsc;

use crate::support::{TestResult, caller, host};

struct Listener {
    received: mpsc::UnboundedSender<SampleSignalled>,
}

impl Plugin for Listener {
    fn id(&self) -> &'static str {
        "listener"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[]
    }

    fn routes(&self) -> Routes {
        Routes::new()
    }

    fn subscriptions(&self) -> Vec<Subscription> {
        let received = self.received.clone();
        vec![Subscription::new(
            "listener.record_signal",
            move |event: SampleSignalled, _state| {
                let received = received.clone();
                async move { received.send(event).map_err(|error| error.to_string()) }
            },
        )]
    }
}

#[tokio::test]
async fn an_event_published_by_one_plugin_reaches_a_subscriber_in_another() -> TestResult {
    let (received, mut inbox) = mpsc::unbounded_channel();
    let host = host(vec![Box::new(Sample), Box::new(Listener { received })]).await?;
    let signaller = caller(&[SIGNAL]);
    let user = signaller.user();

    let answer = host
        .send(
            Method::POST,
            "/api/sample/signals",
            Some(signaller),
            Some(&json!({ "text": "lab 3 is ready" })),
        )
        .await?;

    assert_eq!(answer.status, StatusCode::ACCEPTED);
    let event = tokio::time::timeout(Duration::from_secs(2), inbox.recv())
        .await?
        .ok_or("the listener's channel closed before the event arrived")?;
    assert_eq!(
        event,
        SampleSignalled {
            user,
            text: "lab 3 is ready".to_owned()
        }
    );
    Ok(())
}
