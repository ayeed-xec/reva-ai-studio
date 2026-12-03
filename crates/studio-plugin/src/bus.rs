use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::fmt::Display;
use std::future::Future;
use std::sync::Arc;

use futures::future::BoxFuture;

use crate::PluginState;

type Delivery = BoxFuture<'static, Result<(), String>>;
type Deliver = Arc<dyn Fn(&(dyn Any + Send + Sync), PluginState) -> Option<Delivery> + Send + Sync>;

/// A fact one plugin announces and others may react to.
///
/// Event types live in [`events`](crate::events), so a subscriber names the event without
/// depending on the crate that publishes it.
///
/// ```
/// use studio_plugin::Event;
///
/// #[derive(Clone)]
/// struct LabPublished {
///     lab: String,
/// }
///
/// impl Event for LabPublished {
///     const NAME: &'static str = "labs.published";
/// }
///
/// assert_eq!(LabPublished::NAME, "labs.published");
/// ```
pub trait Event: Clone + Send + Sync + 'static {
    /// The name used in logs, `<plugin id>.<past-tense verb>`.
    const NAME: &'static str;
}

/// A handler for one event type, declared by the plugin that reacts.
///
/// ```
/// use std::convert::Infallible;
///
/// use studio_plugin::Subscription;
/// use studio_plugin::events::SampleSignalled;
///
/// let subscription = Subscription::new("notebooks.log_signal", |event: SampleSignalled, _state| async move {
///     println!("{}", event.text);
///     Ok::<(), Infallible>(())
/// });
///
/// assert_eq!(subscription.event_name(), "sample.signalled");
/// ```
#[derive(Clone)]
pub struct Subscription {
    event: TypeId,
    event_name: &'static str,
    subscriber: &'static str,
    deliver: Deliver,
}

impl Subscription {
    /// Runs `handler` for every published `E`. `subscriber` names the reaction in logs.
    pub fn new<E, F, Fut, Err>(subscriber: &'static str, handler: F) -> Self
    where
        E: Event,
        F: Fn(E, PluginState) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Err>> + Send + 'static,
        Err: Display,
    {
        let deliver: Deliver = Arc::new(move |event, state| {
            let event = event.downcast_ref::<E>()?.clone();
            let reaction = handler(event, state);
            let delivery: Delivery =
                Box::pin(async move { reaction.await.map_err(|error| error.to_string()) });
            Some(delivery)
        });
        Self {
            event: TypeId::of::<E>(),
            event_name: E::NAME,
            subscriber,
            deliver,
        }
    }

    /// The name of the event this subscription handles.
    pub fn event_name(&self) -> &'static str {
        self.event_name
    }

    /// The name of the reaction, such as `people.charge_hours`.
    pub fn subscriber(&self) -> &'static str {
        self.subscriber
    }
}

/// Delivers each published event to the subscriptions for its type, inside the process.
///
/// Delivery is not durable: a subscriber that fails is logged and not retried. Work that must
/// survive a restart belongs on the [`JobQueue`](crate::JobQueue).
///
/// ```
/// use std::convert::Infallible;
///
/// use studio_plugin::events::SampleSignalled;
/// use studio_plugin::{EventBus, Subscription};
///
/// let bus = EventBus::new([Subscription::new(
///     "notebooks.log_signal",
///     |_event: SampleSignalled, _state| async { Ok::<(), Infallible>(()) },
/// )]);
///
/// assert_eq!(bus.subscribers::<SampleSignalled>(), ["notebooks.log_signal"]);
/// ```
#[derive(Clone)]
pub struct EventBus {
    subscriptions: Arc<HashMap<TypeId, Vec<Subscription>>>,
}

impl EventBus {
    /// A bus that delivers to `subscriptions`.
    pub fn new(subscriptions: impl IntoIterator<Item = Subscription>) -> Self {
        let mut by_event: HashMap<TypeId, Vec<Subscription>> = HashMap::new();
        for subscription in subscriptions {
            by_event
                .entry(subscription.event)
                .or_default()
                .push(subscription);
        }
        Self {
            subscriptions: Arc::new(by_event),
        }
    }

    /// The subscribers that receive `E`, in registration order.
    pub fn subscribers<E: Event>(&self) -> Vec<&'static str> {
        self.subscriptions_for::<E>()
            .map(Subscription::subscriber)
            .collect()
    }

    pub(crate) fn publish<E: Event>(&self, event: &E, state: &PluginState) {
        for subscription in self.subscriptions_for::<E>() {
            if !state.features.owner_is_on(subscription.subscriber) {
                continue;
            }
            let Some(delivery) = (subscription.deliver)(event, state.clone()) else {
                continue;
            };
            let subscriber = subscription.subscriber;
            tokio::spawn(async move {
                if let Err(message) = delivery.await {
                    tracing::warn!(event = E::NAME, subscriber, %message, "event subscriber failed");
                }
            });
        }
    }

    fn subscriptions_for<E: Event>(&self) -> impl Iterator<Item = &Subscription> {
        self.subscriptions
            .get(&TypeId::of::<E>())
            .into_iter()
            .flatten()
    }
}
