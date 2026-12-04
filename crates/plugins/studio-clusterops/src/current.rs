use std::sync::{Arc, PoisonError, RwLock};
use std::task::{Context, Poll};

use axum::extract::Request;
use tower::{Layer, Service};

use crate::config::Console;

pub type SharedConsole = Arc<RwLock<Arc<Console>>>;

pub(crate) fn current(console: &SharedConsole) -> Arc<Console> {
    Arc::clone(&console.read().unwrap_or_else(PoisonError::into_inner))
}

#[derive(Clone)]
pub(crate) struct Current(pub(crate) SharedConsole);

impl<S> Layer<S> for Current {
    type Service = WithCurrent<S>;

    fn layer(&self, inner: S) -> WithCurrent<S> {
        WithCurrent {
            inner,
            console: Arc::clone(&self.0),
        }
    }
}

#[derive(Clone)]
pub(crate) struct WithCurrent<S> {
    inner: S,
    console: SharedConsole,
}

impl<S: Service<Request>> Service<Request> for WithCurrent<S> {
    type Response = S::Response;
    type Error = S::Error;
    type Future = S::Future;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), S::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, mut request: Request) -> S::Future {
        request.extensions_mut().insert(current(&self.console));
        self.inner.call(request)
    }
}
