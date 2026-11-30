use std::collections::{BTreeSet, HashMap};
use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::Arc;

use roder_protocol::JsonRpcError;
use serde::de::DeserializeOwned;

use crate::server::{AppServer, invalid_params};

/// Boxed future returned by [`RpcMethodHandler::call`].
pub type RpcFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, JsonRpcError>> + Send + 'a>>;

/// Extensible trait for JSON-RPC method handlers registered on [`RpcRouter`].
pub trait RpcMethodHandler<S = AppServer>: Send + Sync {
    fn call<'a>(&'a self, state: &'a S, params: Option<serde_json::Value>) -> RpcFuture<'a>;
}

/// Dispatch table mapping JSON-RPC method names to typed [`RpcMethodHandler`]s.
pub struct RpcRouter<S = AppServer> {
    handlers: HashMap<&'static str, Arc<dyn RpcMethodHandler<S>>>,
}

impl<S> Default for RpcRouter<S> {
    fn default() -> Self {
        Self {
            handlers: HashMap::new(),
        }
    }
}

impl<S: Send + Sync + 'static> RpcRouter<S> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a custom [`RpcMethodHandler`] implementation for `method`.
    pub fn register(
        &mut self,
        method: &'static str,
        handler: impl RpcMethodHandler<S> + 'static,
    ) -> &mut Self {
        let prev = self.handlers.insert(method, Arc::new(handler));
        assert!(
            prev.is_none(),
            "duplicate JSON-RPC handler registered for method '{method}'"
        );
        self
    }

    /// Register a handler that ignores params.
    pub fn no_params<F>(&mut self, method: &'static str, f: F) -> &mut Self
    where
        F: for<'a> Fn(&'a S) -> RpcFuture<'a> + Send + Sync + 'static,
    {
        self.register(method, NoParamsHandler(f))
    }

    /// Register a handler whose params are required and decoded into `P`.
    pub fn typed<P, F>(&mut self, method: &'static str, f: F) -> &mut Self
    where
        P: DeserializeOwned + Send + Sync + 'static,
        F: for<'a> Fn(&'a S, P) -> RpcFuture<'a> + Send + Sync + 'static,
    {
        self.register(
            method,
            TypedHandler {
                f,
                _marker: PhantomData,
            },
        )
    }

    /// Register a handler whose params default via `P::default()` when omitted.
    pub fn default_params<P, F>(&mut self, method: &'static str, f: F) -> &mut Self
    where
        P: DeserializeOwned + Default + Send + Sync + 'static,
        F: for<'a> Fn(&'a S, P) -> RpcFuture<'a> + Send + Sync + 'static,
    {
        self.register(
            method,
            DefaultParamsHandler {
                f,
                _marker: PhantomData,
            },
        )
    }

    /// Register a handler whose omitted params decode as `{}` into `P`.
    pub fn optional_object<P, F>(&mut self, method: &'static str, f: F) -> &mut Self
    where
        P: DeserializeOwned + Send + Sync + 'static,
        F: for<'a> Fn(&'a S, P) -> RpcFuture<'a> + Send + Sync + 'static,
    {
        self.register(
            method,
            OptionalObjectHandler {
                f,
                _marker: PhantomData,
            },
        )
    }

    /// Register a handler that receives the raw optional JSON params value.
    pub fn raw<F>(&mut self, method: &'static str, f: F) -> &mut Self
    where
        F: for<'a> Fn(&'a S, Option<serde_json::Value>) -> RpcFuture<'a> + Send + Sync + 'static,
    {
        self.register(method, RawHandler(f))
    }

    /// Dispatch a JSON-RPC method call against `state`.
    pub fn dispatch<'a>(
        &'a self,
        state: &'a S,
        method: &str,
        params: Option<serde_json::Value>,
    ) -> RpcFuture<'a> {
        match self.handlers.get(method) {
            Some(handler) => handler.call(state, params),
            None => Box::pin(async { Err(method_not_found()) }),
        }
    }

    /// Return the sorted set of all registered JSON-RPC method names.
    pub fn registered_methods(&self) -> BTreeSet<&'static str> {
        self.handlers.keys().copied().collect()
    }
}

struct NoParamsHandler<F>(F);

impl<S, F> RpcMethodHandler<S> for NoParamsHandler<F>
where
    F: for<'a> Fn(&'a S) -> RpcFuture<'a> + Send + Sync + 'static,
{
    fn call<'a>(&'a self, state: &'a S, _params: Option<serde_json::Value>) -> RpcFuture<'a> {
        (self.0)(state)
    }
}

struct TypedHandler<P, F> {
    f: F,
    _marker: PhantomData<fn(P)>,
}

impl<S, P, F> RpcMethodHandler<S> for TypedHandler<P, F>
where
    P: DeserializeOwned + Send + Sync + 'static,
    F: for<'a> Fn(&'a S, P) -> RpcFuture<'a> + Send + Sync + 'static,
{
    fn call<'a>(&'a self, state: &'a S, params: Option<serde_json::Value>) -> RpcFuture<'a> {
        let parsed = match params {
            Some(raw) => serde_json::from_value::<P>(raw).map_err(invalid_params),
            None => Err(missing_params()),
        };
        match parsed {
            Ok(p) => (self.f)(state, p),
            Err(err) => Box::pin(async move { Err(err) }),
        }
    }
}

struct DefaultParamsHandler<P, F> {
    f: F,
    _marker: PhantomData<fn(P)>,
}

impl<S, P, F> RpcMethodHandler<S> for DefaultParamsHandler<P, F>
where
    P: DeserializeOwned + Default + Send + Sync + 'static,
    F: for<'a> Fn(&'a S, P) -> RpcFuture<'a> + Send + Sync + 'static,
{
    fn call<'a>(&'a self, state: &'a S, params: Option<serde_json::Value>) -> RpcFuture<'a> {
        let parsed = params
            .map(serde_json::from_value::<P>)
            .transpose()
            .map_err(invalid_params)
            .map(Option::unwrap_or_default);
        match parsed {
            Ok(p) => (self.f)(state, p),
            Err(err) => Box::pin(async move { Err(err) }),
        }
    }
}

struct OptionalObjectHandler<P, F> {
    f: F,
    _marker: PhantomData<fn(P)>,
}

impl<S, P, F> RpcMethodHandler<S> for OptionalObjectHandler<P, F>
where
    P: DeserializeOwned + Send + Sync + 'static,
    F: for<'a> Fn(&'a S, P) -> RpcFuture<'a> + Send + Sync + 'static,
{
    fn call<'a>(&'a self, state: &'a S, params: Option<serde_json::Value>) -> RpcFuture<'a> {
        let raw = params.unwrap_or_else(|| serde_json::json!({}));
        match serde_json::from_value::<P>(raw).map_err(invalid_params) {
            Ok(p) => (self.f)(state, p),
            Err(err) => Box::pin(async move { Err(err) }),
        }
    }
}

struct RawHandler<F>(F);

impl<S, F> RpcMethodHandler<S> for RawHandler<F>
where
    F: for<'a> Fn(&'a S, Option<serde_json::Value>) -> RpcFuture<'a> + Send + Sync + 'static,
{
    fn call<'a>(&'a self, state: &'a S, params: Option<serde_json::Value>) -> RpcFuture<'a> {
        (self.0)(state, params)
    }
}

fn missing_params() -> JsonRpcError {
    JsonRpcError {
        code: -32602,
        message: "Missing params".to_string(),
        data: None,
    }
}

fn method_not_found() -> JsonRpcError {
    JsonRpcError {
        code: -32601,
        message: "Method not found".to_string(),
        data: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::json;

    struct DummyState {
        prefix: &'static str,
    }

    #[derive(Deserialize, Default)]
    struct EchoParams {
        #[serde(default)]
        text: String,
    }

    #[tokio::test]
    async fn dispatches_typed_default_and_unknown_methods() {
        let mut router = RpcRouter::<DummyState>::new();
        router
            .no_params("ping", |s| Box::pin(async move { Ok(json!(s.prefix)) }))
            .typed::<EchoParams, _>("echo", |s, p| {
                Box::pin(async move { Ok(json!(format!("{}:{}", s.prefix, p.text))) })
            })
            .default_params::<EchoParams, _>("opt", |_, p| {
                Box::pin(async move { Ok(json!(p.text)) })
            });

        let state = DummyState { prefix: "ok" };
        assert_eq!(
            router.dispatch(&state, "ping", None).await.unwrap(),
            json!("ok")
        );
        assert_eq!(
            router
                .dispatch(&state, "echo", Some(json!({"text": "hi"})))
                .await
                .unwrap(),
            json!("ok:hi")
        );
        assert_eq!(
            router
                .dispatch(&state, "echo", None)
                .await
                .unwrap_err()
                .code,
            -32602
        );
        assert_eq!(
            router.dispatch(&state, "opt", None).await.unwrap(),
            json!("")
        );
        assert_eq!(
            router
                .dispatch(&state, "nope", None)
                .await
                .unwrap_err()
                .code,
            -32601
        );
    }

    #[test]
    #[should_panic(expected = "duplicate JSON-RPC handler")]
    fn panics_on_duplicate_registration() {
        let mut router = RpcRouter::<DummyState>::new();
        router
            .no_params("dup", |_| Box::pin(async { Ok(json!(null)) }))
            .no_params("dup", |_| Box::pin(async { Ok(json!(null)) }));
    }
}
