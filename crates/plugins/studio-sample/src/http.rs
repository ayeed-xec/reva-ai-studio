use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use studio_plugin::events::SampleSignalled;
use studio_plugin::{Caller, PluginState, UserId};

#[derive(Serialize)]
pub(crate) struct CallerResponse {
    user_id: UserId,
}

#[derive(Deserialize)]
pub(crate) struct SignalRequest {
    text: String,
}

pub(crate) async fn caller(caller: Caller) -> Json<CallerResponse> {
    Json(CallerResponse {
        user_id: caller.user(),
    })
}

pub(crate) async fn signal(
    State(state): State<PluginState>,
    caller: Caller,
    Json(request): Json<SignalRequest>,
) -> StatusCode {
    state.publish(&SampleSignalled {
        user: caller.user(),
        text: request.text,
    });
    StatusCode::ACCEPTED
}
