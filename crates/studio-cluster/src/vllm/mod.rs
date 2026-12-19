mod config;
mod route;
mod sse;
mod stream;
mod wire;

use std::time::Duration;

use async_trait::async_trait;
use reqwest::{RequestBuilder, Response, StatusCode};
use serde::Serialize;
use serde::de::DeserializeOwned;
use studio_ports::inference::{
    ChatRequest, CompletionRequest, EmbeddingRequest, Embeddings, InferenceBackend, InferenceError,
    ModelId, ModelInfo, Tier, TokenStream, ToolChatError, ToolChatRequest, ToolTokenStream,
};
use uuid::Uuid;

pub use self::config::{RouterConfig, RouterSetupError, RouterTimeouts, TierRoute};
use self::route::{Operation, Route};
use self::stream::{Waits, token_stream, tool_token_stream};
use self::wire::{
    ChatBody, CompletionBody, EmbeddingBody, EmbeddingList, ErrorBody, ModelList, ToolChatBody,
};

const CONNECT_RETRY_DELAY: Duration = Duration::from_millis(250);

pub struct VllmRouter {
    http: reqwest::Client,
    student: Route,
    researcher: Route,
    timeouts: RouterTimeouts,
    default_model: Option<ModelId>,
}

impl VllmRouter {
    pub fn new(http: reqwest::Client, config: RouterConfig) -> Result<Self, RouterSetupError> {
        Ok(Self {
            http,
            student: Route::new(Tier::Student, config.student)?,
            researcher: Route::new(Tier::Researcher, config.researcher)?,
            timeouts: config.timeouts,
            default_model: None,
        })
    }

    #[must_use]
    pub fn with_default_model(mut self, model: ModelId) -> Self {
        self.default_model = Some(model);
        self
    }

    fn route(&self, tier: Tier) -> &Route {
        match tier {
            Tier::Student => &self.student,
            Tier::Researcher => &self.researcher,
        }
    }

    async fn list(&self, route: &Route) -> Result<Vec<ModelInfo>, InferenceError> {
        let response = self
            .send(route, || route.request(&self.http, Operation::Models, None))
            .await?;
        let status = response.status();
        if !status.is_success() {
            let detail = self.detail(response).await;
            return Err(route.refusal(Operation::Models, status, detail));
        }
        let list: ModelList = self.read(route, Operation::Models, response).await?;
        let mut models = route.describe(list);
        if let Some(default) = &self.default_model {
            models.sort_by_key(|info| info.id != *default);
        }
        Ok(models)
    }

    async fn post(
        &self,
        route: &Route,
        operation: Operation,
        model: &ModelId,
        user: Option<Uuid>,
        body: &(impl Serialize + Sync),
    ) -> Result<Response, InferenceError> {
        let response = self
            .send(route, || {
                route.request(&self.http, operation, user).json(body)
            })
            .await?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let detail = self.detail(response).await;
        if may_name_a_missing_model(status) && !self.serves(route, model).await {
            return Err(InferenceError::ModelNotFound(model.clone()));
        }
        Err(route.refusal(operation, status, detail))
    }

    async fn send(
        &self,
        route: &Route,
        request: impl Fn() -> RequestBuilder,
    ) -> Result<Response, InferenceError> {
        let mut retried = false;
        loop {
            match tokio::time::timeout(self.timeouts.answer, request().send()).await {
                Ok(Ok(response)) => return Ok(response),
                Ok(Err(error)) if error.is_connect() && !retried => {
                    retried = true;
                    tokio::time::sleep(CONNECT_RETRY_DELAY).await;
                }
                Ok(Err(error)) => return Err(route.unreachable(&error)),
                Err(_) => return Err(route.silent(self.timeouts.answer)),
            }
        }
    }

    async fn serves(&self, route: &Route, model: &ModelId) -> bool {
        self.list(route)
            .await
            .map_or(true, |models| models.iter().any(|info| info.id == *model))
    }

    async fn detail(&self, response: Response) -> String {
        let status = response.status();
        let text = tokio::time::timeout(self.timeouts.answer, response.text()).await;
        text.ok()
            .and_then(Result::ok)
            .and_then(|text| ErrorBody::read(&text))
            .unwrap_or_else(|| status.to_string())
    }

    async fn read<T: DeserializeOwned>(
        &self,
        route: &Route,
        operation: Operation,
        response: Response,
    ) -> Result<T, InferenceError> {
        tokio::time::timeout(self.timeouts.answer, response.json::<T>())
            .await
            .map_err(|_| route.silent(self.timeouts.answer))?
            .map_err(|error| route.malformed(operation, &error.to_string()))
    }

    async fn stream(
        &self,
        tier: Tier,
        operation: Operation,
        model: &ModelId,
        user: Option<Uuid>,
        body: &(impl Serialize + Sync),
    ) -> Result<TokenStream, InferenceError> {
        let response = self
            .post(self.route(tier), operation, model, user, body)
            .await?;
        Ok(token_stream(
            Box::pin(response.bytes_stream()),
            Waits::from(self.timeouts),
        ))
    }
}

const TOOL_CALLING_FLAGS: [&str; 2] = ["enable-auto-tool-choice", "tool-call-parser"];

fn tools_refused(error: InferenceError, request: &ToolChatRequest) -> ToolChatError {
    let names_the_flags = |detail: &str| {
        let detail = detail.to_lowercase();
        TOOL_CALLING_FLAGS.iter().any(|flag| detail.contains(flag))
    };
    match error {
        InferenceError::Rejected(detail) | InferenceError::Unavailable(detail)
            if !request.tools.is_empty() && names_the_flags(&detail) =>
        {
            ToolChatError::NotEnabled {
                model: request.model.clone(),
                detail,
            }
        }
        other => other.into(),
    }
}

fn may_name_a_missing_model(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND | StatusCode::UNPROCESSABLE_ENTITY
    )
}

#[async_trait]
impl InferenceBackend for VllmRouter {
    async fn models(&self, tier: Tier) -> Result<Vec<ModelInfo>, InferenceError> {
        self.list(self.route(tier)).await
    }

    async fn chat(&self, tier: Tier, request: ChatRequest) -> Result<TokenStream, InferenceError> {
        let body = ChatBody::from(&request);
        self.stream(tier, Operation::Chat, &request.model, request.user, &body)
            .await
    }

    async fn chat_with_tools(
        &self,
        tier: Tier,
        request: ToolChatRequest,
    ) -> Result<ToolTokenStream, ToolChatError> {
        let body = ToolChatBody::new(&request)?;
        let response = self
            .post(
                self.route(tier),
                Operation::Chat,
                &request.model,
                request.user,
                &body,
            )
            .await
            .map_err(|error| tools_refused(error, &request))?;
        Ok(tool_token_stream(
            Box::pin(response.bytes_stream()),
            Waits::from(self.timeouts),
        ))
    }

    async fn complete(
        &self,
        tier: Tier,
        request: CompletionRequest,
    ) -> Result<TokenStream, InferenceError> {
        let body = CompletionBody::new(&request)?;
        self.stream(
            tier,
            Operation::Completion,
            &request.model,
            request.user,
            &body,
        )
        .await
    }

    async fn embed(
        &self,
        tier: Tier,
        request: EmbeddingRequest,
    ) -> Result<Embeddings, InferenceError> {
        let route = self.route(tier);
        let body = EmbeddingBody::from(&request);
        let response = self
            .post(
                route,
                Operation::Embedding,
                &request.model,
                request.user,
                &body,
            )
            .await?;
        let list: EmbeddingList = self.read(route, Operation::Embedding, response).await?;
        let inputs = request.inputs.len();
        list.into_ordered(inputs).ok_or_else(|| {
            route.malformed(
                Operation::Embedding,
                &format!("the answer does not hold one embedding for each of the {inputs} inputs"),
            )
        })
    }
}
