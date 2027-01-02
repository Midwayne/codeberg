//! `GenaiProvider` wrapping `genai::Client` behind the `LlmProvider` trait.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use genai::{Client, ServiceTarget, WebConfig};
use tokio_util::sync::CancellationToken;

use crate::error::{classify_genai_error, LlmError};
use crate::genai_request::build_genai_request;
use crate::genai_stream::into_model_event_stream;
use crate::provider::{LlmProvider, ModelEventStream};
use crate::target_resolver::{resolve_target, ClientCacheKey, ResolvedTarget};
use crate::types::ModelRequest;

const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// Live LLM provider backed by OSS `genai` 0.7 with per-target routing and pooled clients.
#[derive(Debug, Default, Clone)]
pub struct GenaiProvider {
    clients: Arc<Mutex<HashMap<ClientCacheKey, Client>>>,
}

impl GenaiProvider {
    /// Creates a new `GenaiProvider` with an empty client pool.
    pub fn new() -> Self {
        Self::default()
    }

    fn client_for(&self, target: &ResolvedTarget) -> Result<Client, LlmError> {
        if let Some(key) = &target.cache_key {
            let guard = self.clients.lock().map_err(|_| LlmError::Provider {
                code: None,
                message: "client cache lock poisoned".to_owned(),
            })?;

            if let Some(client) = guard.get(key) {
                return Ok(client.clone());
            }
        }

        let client = build_client(target)?;

        if let Some(key) = &target.cache_key {
            let mut guard = self.clients.lock().map_err(|_| LlmError::Provider {
                code: None,
                message: "client cache lock poisoned".to_owned(),
            })?;

            guard.entry(key.clone()).or_insert_with(|| client.clone());
        }

        Ok(client)
    }
}

#[async_trait]
impl LlmProvider for GenaiProvider {
    async fn stream(
        &self,
        req: ModelRequest,
        cancel: CancellationToken,
    ) -> Result<ModelEventStream, LlmError> {
        if cancel.is_cancelled() {
            return Err(LlmError::Cancelled);
        }

        let resolved = resolve_target(&req.target)?;
        let client = self.client_for(&resolved)?;
        let (chat_req, chat_options) =
            build_genai_request(&req, resolved.adapter_kind, resolved.headers)?;

        let response = tokio::select! {
            biased;
            () = cancel.cancelled() => return Err(LlmError::Cancelled),
            res = client.exec_chat_stream(&resolved.model_name, chat_req, Some(&chat_options)) => {
                res.map_err(classify_genai_error)?
            }
        };

        Ok(into_model_event_stream(
            response.stream,
            resolved.adapter_kind,
            cancel,
        ))
    }
}

fn build_client(target: &ResolvedTarget) -> Result<Client, LlmError> {
    let endpoint = target.endpoint.clone();
    let auth = target.auth.clone();
    let adapter_kind = target.adapter_kind;

    Client::builder()
        .with_web_config(WebConfig::default().with_connect_timeout(DEFAULT_CONNECT_TIMEOUT))
        .with_adapter_kind(adapter_kind)
        .with_service_target_resolver_fn(move |mut service_target: ServiceTarget| {
            service_target.endpoint = endpoint.clone();
            service_target.auth = auth.clone();
            service_target.model =
                genai::ModelIden::new(adapter_kind, service_target.model.model_name);
            Ok(service_target)
        })
        .build()
        .map_err(classify_genai_error)
}
