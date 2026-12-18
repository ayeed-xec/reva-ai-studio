use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::{Arc, OnceLock, PoisonError, RwLock};
use std::time::Duration;

use sqlx::PgPool;
use studio_ports::inference::{InferenceBackend, ModelId, ModelInfo, ModelKind, Tier};
use studio_ports::lab_hours::{LabHours, NoLabHours};
use studio_ports::labs::LabAccess;
use studio_ports::traces::{ModelTraces, NoTraces};
use tokio::sync::Mutex;
use tokio::time::Instant;

use crate::domain::{PerClass, Settings};
use crate::error::GatewayError;
use crate::keys::gate::KeyPace;
use crate::private::{NoPrivateModels, PrivateModels};
use crate::scheduler::{Limits, Scheduler};
use crate::store;

const CONTEXT_FRESH_FOR: Duration = Duration::from_secs(60);
const OPENAI_PATH: &str = "/api/gateway/v1";
const CONTEXT_RETRY_AFTER: Duration = Duration::from_secs(5);
const CONTEXT_LOOKUP_LIMIT: Duration = Duration::from_secs(3);
const MOST_KNOWN_CONTEXTS: usize = 1024;

#[derive(Clone, Copy)]
struct Listed {
    until: Instant,
    context: Option<NonZeroU32>,
}

impl Listed {
    fn fresh(&self) -> bool {
        Instant::now() < self.until
    }
}

type KnownContexts = HashMap<ModelId, Listed>;

pub struct Gateway {
    pub inference: Arc<dyn InferenceBackend>,
    pub labs: Arc<dyn LabAccess>,
    pub private: Arc<dyn PrivateModels>,
    pub scheduler: Arc<Scheduler>,
    pub traces: Arc<dyn ModelTraces>,
    pub key_pace: KeyPace,
    lab_hours: OnceLock<Arc<dyn LabHours>>,
    settings: RwLock<Option<Settings>>,
    loading: Mutex<()>,
    contexts: RwLock<KnownContexts>,
    address: OnceLock<String>,
    lists_asked: RwLock<HashMap<Tier, Instant>>,
    looking_up: Mutex<()>,
}

impl Gateway {
    pub fn new(inference: Arc<dyn InferenceBackend>, labs: Arc<dyn LabAccess>) -> Self {
        Self::with_private(
            inference,
            labs,
            Arc::new(NoPrivateModels),
            Arc::new(NoTraces),
        )
    }

    pub fn with_private(
        inference: Arc<dyn InferenceBackend>,
        labs: Arc<dyn LabAccess>,
        private: Arc<dyn PrivateModels>,
        traces: Arc<dyn ModelTraces>,
    ) -> Self {
        Self {
            inference,
            labs,
            private,
            traces,
            key_pace: KeyPace::default(),
            lab_hours: OnceLock::new(),
            scheduler: Scheduler::new(Limits {
                capacity: 0,
                per_user: 0,
                waiting: 0,
                per_user_waiting: 0,
                budget: Duration::ZERO,
                slots: PerClass::default(),
            }),
            settings: RwLock::new(None),
            loading: Mutex::new(()),
            contexts: RwLock::new(HashMap::new()),
            address: OnceLock::new(),
            lists_asked: RwLock::new(HashMap::new()),
            looking_up: Mutex::new(()),
        }
    }

    pub fn serve_at(&self, studio: &str) {
        let address = format!("{}{OPENAI_PATH}", studio.trim_end_matches('/'));
        if self.address.set(address).is_err() {
            tracing::warn!("the gateway was given its public address more than once");
        }
    }

    pub fn read_lab_hours(&self, hours: Arc<dyn LabHours>) {
        if self.lab_hours.set(hours).is_err() {
            tracing::warn!("the gateway was given the running labs more than once");
        }
    }

    pub fn lab_hours(&self) -> Arc<dyn LabHours> {
        self.lab_hours
            .get()
            .map_or_else(|| Arc::new(NoLabHours) as Arc<dyn LabHours>, Arc::clone)
    }

    pub fn address(&self) -> Option<String> {
        self.address.get().cloned()
    }

    pub async fn settings(&self, pool: &PgPool) -> Result<Settings, GatewayError> {
        if let Some(settings) = self.cached() {
            return Ok(settings);
        }
        let _loading = self.loading.lock().await;
        if let Some(settings) = self.cached() {
            return Ok(settings);
        }
        let settings = store::settings(pool).await?;
        self.apply(settings);
        Ok(settings)
    }

    pub fn apply(&self, settings: Settings) {
        *self
            .settings
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Some(settings);
        self.scheduler.reconfigure(Limits::from(settings));
    }

    pub async fn context_of(&self, tiers: &[Tier], model: &ModelId) -> Option<NonZeroU32> {
        if let Some(known) = self.known_context(model) {
            return known.context;
        }
        let given_up_at = Instant::now() + CONTEXT_LOOKUP_LIMIT;
        let looked_up =
            tokio::time::timeout_at(given_up_at, self.look_up(tiers, model, given_up_at)).await;
        looked_up.unwrap_or_else(|_| {
            self.remember_unknown(model);
            None
        })
    }

    async fn look_up(
        &self,
        tiers: &[Tier],
        model: &ModelId,
        given_up_at: Instant,
    ) -> Option<NonZeroU32> {
        let _looking_up = self.looking_up.lock().await;
        if let Some(known) = self.known_context(model) {
            return known.context;
        }
        let due = self.lists_due(tiers);
        if due.is_empty() || Instant::now() >= given_up_at {
            self.remember_unknown(model);
            return None;
        }
        if let Some(found) = self.listed(&due, model).await {
            return found.context;
        }
        self.remember_unknown(model);
        None
    }

    fn lists_due(&self, tiers: &[Tier]) -> Vec<Tier> {
        let asked = self
            .lists_asked
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        tiers
            .iter()
            .copied()
            .filter(|tier| {
                asked
                    .get(tier)
                    .is_none_or(|at| at.elapsed() >= CONTEXT_RETRY_AFTER)
            })
            .collect()
    }

    async fn listed(&self, tiers: &[Tier], model: &ModelId) -> Option<Listed> {
        for &tier in tiers {
            self.lists_asked
                .write()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(tier, Instant::now());
            let Ok(listed) = self.inference.models(tier).await else {
                continue;
            };
            if let Some(found) = self.remember(listed, model) {
                return Some(found);
            }
        }
        None
    }

    fn remember(&self, listed: Vec<ModelInfo>, model: &ModelId) -> Option<Listed> {
        let until = Instant::now() + CONTEXT_FRESH_FOR;
        let mut found = None;
        let mut contexts = self
            .contexts
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        for info in listed
            .into_iter()
            .filter(|info| info.kind == ModelKind::Chat)
        {
            let entry = Listed {
                until,
                context: info.context_tokens,
            };
            if info.id == *model {
                found = Some(entry);
            }
            contexts.insert(info.id, entry);
        }
        found
    }

    fn remember_unknown(&self, model: &ModelId) {
        let mut contexts = self
            .contexts
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        contexts.retain(|_, listed| listed.fresh());
        if contexts.contains_key(model) {
            return;
        }
        if contexts.len() < MOST_KNOWN_CONTEXTS {
            contexts.insert(
                model.clone(),
                Listed {
                    until: Instant::now() + CONTEXT_RETRY_AFTER,
                    context: None,
                },
            );
        }
    }

    fn known_context(&self, model: &ModelId) -> Option<Listed> {
        self.contexts
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(model)
            .filter(|listed| listed.fresh())
            .copied()
    }

    fn cached(&self) -> Option<Settings> {
        *self.settings.read().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use async_trait::async_trait;
    use studio_ports::fakes::InMemoryLabAccess;
    use studio_ports::inference::{
        ChatRequest, CompletionRequest, EmbeddingRequest, Embeddings, InferenceError, TokenStream,
        ToolChatError, ToolChatRequest, ToolTokenStream,
    };

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    enum Listing {
        Lists(Vec<(&'static str, Option<u32>)>),
        Fails,
        NeverAnswers,
    }

    struct Counted {
        listing: std::sync::Mutex<Listing>,
        lists: AtomicUsize,
    }

    impl Counted {
        fn gateway(listing: Listing) -> (Arc<Self>, Gateway) {
            let backend = Arc::new(Self {
                listing: std::sync::Mutex::new(listing),
                lists: AtomicUsize::new(0),
            });
            let gateway = Gateway::new(backend.clone(), Arc::new(InMemoryLabAccess::new()));
            (backend, gateway)
        }

        fn becomes(&self, listing: Listing) {
            *self.listing.lock().unwrap_or_else(PoisonError::into_inner) = listing;
        }

        fn lists(&self) -> usize {
            self.lists.load(Ordering::SeqCst)
        }
    }

    fn unused<T>() -> Result<T, InferenceError> {
        Err(InferenceError::Unavailable(
            "only the model list is used here".to_owned(),
        ))
    }

    #[async_trait]
    impl InferenceBackend for Counted {
        async fn models(&self, _tier: Tier) -> Result<Vec<ModelInfo>, InferenceError> {
            self.lists.fetch_add(1, Ordering::SeqCst);
            let listed = match &*self.listing.lock().unwrap_or_else(PoisonError::into_inner) {
                Listing::Lists(models) => Some(models.clone()),
                Listing::Fails => return unused(),
                Listing::NeverAnswers => None,
            };
            let Some(listed) = listed else {
                return std::future::pending().await;
            };
            listed
                .into_iter()
                .map(|(name, context)| {
                    Ok(ModelInfo {
                        id: ModelId::new(name)
                            .map_err(|error| InferenceError::Unavailable(error.to_string()))?,
                        kind: ModelKind::Chat,
                        vision: false,
                        context_tokens: context.and_then(NonZeroU32::new),
                    })
                })
                .collect()
        }

        async fn chat(&self, _: Tier, _: ChatRequest) -> Result<TokenStream, InferenceError> {
            unused()
        }

        async fn chat_with_tools(
            &self,
            _: Tier,
            _: ToolChatRequest,
        ) -> Result<ToolTokenStream, ToolChatError> {
            Ok(unused()?)
        }

        async fn complete(
            &self,
            _: Tier,
            _: CompletionRequest,
        ) -> Result<TokenStream, InferenceError> {
            unused()
        }

        async fn embed(&self, _: Tier, _: EmbeddingRequest) -> Result<Embeddings, InferenceError> {
            unused()
        }
    }

    const BOTH: [Tier; 2] = [Tier::Student, Tier::Researcher];

    #[tokio::test(start_paused = true)]
    async fn a_listed_context_is_read_once_and_kept_for_a_minute() -> TestResult {
        let (upstream, gateway) =
            Counted::gateway(Listing::Lists(vec![("class-model", Some(8192))]));
        let model = ModelId::new("class-model")?;

        for _ in 0..3 {
            assert_eq!(
                gateway.context_of(&BOTH, &model).await,
                NonZeroU32::new(8192)
            );
        }
        assert_eq!(upstream.lists(), 1);
        tokio::time::advance(CONTEXT_FRESH_FOR).await;
        gateway.context_of(&BOTH, &model).await;

        assert_eq!(upstream.lists(), 2);
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn a_model_the_router_does_not_list_is_not_looked_up_again_for_a_few_seconds()
    -> TestResult {
        let (upstream, gateway) =
            Counted::gateway(Listing::Lists(vec![("another-model", Some(4096))]));
        let model = ModelId::new("class-model")?;

        for _ in 0..5 {
            assert_eq!(gateway.context_of(&BOTH, &model).await, None);
        }
        assert_eq!(upstream.lists(), 2);
        upstream.becomes(Listing::Lists(vec![("class-model", Some(8192))]));
        tokio::time::advance(CONTEXT_RETRY_AFTER).await;

        assert_eq!(
            gateway.context_of(&BOTH, &model).await,
            NonZeroU32::new(8192)
        );
        assert_eq!(upstream.lists(), 3);
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn a_failing_model_list_is_not_asked_again_by_every_request() -> TestResult {
        let (upstream, gateway) = Counted::gateway(Listing::Fails);
        let model = ModelId::new("class-model")?;

        for _ in 0..5 {
            assert_eq!(gateway.context_of(&[Tier::Student], &model).await, None);
        }
        assert_eq!(upstream.lists(), 1);
        tokio::time::advance(CONTEXT_RETRY_AFTER).await;
        gateway.context_of(&[Tier::Student], &model).await;

        assert_eq!(upstream.lists(), 2);
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn a_model_list_that_never_answers_is_given_up_on_and_the_request_goes_on() -> TestResult
    {
        let (upstream, gateway) = Counted::gateway(Listing::NeverAnswers);
        let model = ModelId::new("class-model")?;
        let asked = Instant::now();

        let first = gateway.context_of(&BOTH, &model).await;
        let waited = asked.elapsed();
        let second = gateway.context_of(&BOTH, &model).await;

        assert_eq!((first, second), (None, None));
        assert_eq!(waited, CONTEXT_LOOKUP_LIMIT);
        assert_eq!(asked.elapsed(), CONTEXT_LOOKUP_LIMIT);
        assert_eq!(upstream.lists(), 1);
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn requests_that_arrive_together_share_one_look_at_the_model_list() -> TestResult {
        let (upstream, gateway) = Counted::gateway(Listing::NeverAnswers);
        let model = ModelId::new("class-model")?;

        let answers = futures::future::join_all(
            (0..20).map(|_| gateway.context_of(&[Tier::Student], &model)),
        )
        .await;

        assert!(answers.iter().all(Option::is_none));
        assert_eq!(upstream.lists(), 1);
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn requests_for_different_models_wait_no_longer_than_one_lookup_in_all() -> TestResult {
        let (upstream, gateway) = Counted::gateway(Listing::NeverAnswers);
        let models = (0..4)
            .map(|number| ModelId::new(format!("class-model-{number}")))
            .collect::<Result<Vec<_>, _>>()?;
        let asked = Instant::now();

        let answers = futures::future::join_all(
            models
                .iter()
                .map(|model| gateway.context_of(&[Tier::Student], model)),
        )
        .await;

        assert!(answers.iter().all(Option::is_none));
        assert_eq!(asked.elapsed(), CONTEXT_LOOKUP_LIMIT);
        assert_eq!(upstream.lists(), 1);
        for model in &models {
            assert_eq!(gateway.context_of(&[Tier::Student], model).await, None);
        }
        assert_eq!(asked.elapsed(), CONTEXT_LOOKUP_LIMIT);
        assert_eq!(upstream.lists(), 1);
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn made_up_names_share_one_look_at_the_model_list() -> TestResult {
        for listing in [
            Listing::Lists(vec![("class-model", Some(8192))]),
            Listing::Fails,
        ] {
            let (upstream, gateway) = Counted::gateway(listing);

            for number in 0..200 {
                let model = ModelId::new(format!("made-up-{number}"))?;
                assert_eq!(gateway.context_of(&BOTH, &model).await, None);
            }
            assert_eq!(upstream.lists(), BOTH.len());
            tokio::time::advance(CONTEXT_RETRY_AFTER).await;
            let model = ModelId::new("made-up-after-a-while")?;
            gateway.context_of(&BOTH, &model).await;

            assert_eq!(upstream.lists(), BOTH.len() * 2);
        }
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn a_listed_context_is_not_forgotten_when_a_later_lookup_gives_up() -> TestResult {
        let (upstream, gateway) =
            Counted::gateway(Listing::Lists(vec![("class-model", Some(8192))]));
        let model = ModelId::new("class-model")?;

        assert_eq!(
            gateway.context_of(&BOTH, &model).await,
            NonZeroU32::new(8192)
        );
        gateway.remember_unknown(&model);
        upstream.becomes(Listing::NeverAnswers);

        assert_eq!(
            gateway.context_of(&BOTH, &model).await,
            NonZeroU32::new(8192)
        );
        assert_eq!(upstream.lists(), 1);
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn names_nobody_serves_do_not_pile_up() -> TestResult {
        let (_, gateway) = Counted::gateway(Listing::Fails);

        for number in 0..MOST_KNOWN_CONTEXTS.saturating_add(50) {
            let model = ModelId::new(format!("made-up-{number}"))?;
            gateway.context_of(&[Tier::Student], &model).await;
        }
        let known = gateway
            .contexts
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .len();

        assert_eq!(known, MOST_KNOWN_CONTEXTS);
        Ok(())
    }
}
