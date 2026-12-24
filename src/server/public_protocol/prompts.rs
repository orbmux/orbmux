//! An ID at a relay binds a request to one destination. Only an execution
//! checkpoint can establish that the draft or follow-up was accepted.
use super::{
    Access, Error, Operation, Runtime, Success, VERSION, bearer_token, bindings, blocking,
    check_access, queue::Delivery, routing, targeted,
};
use crate::{
    catalog::operator_summary,
    config::address_parts,
    model::{Control, State as Thread, check_text},
    store::Store,
};
use axum::{
    Extension, Json,
    extract::{State, rejection::JsonRejection},
    http::HeaderMap,
};
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use uuid::Uuid;

// An explicit null must never silently turn a retry into an unkeyed write.
fn present_id<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Uuid>, D::Error> {
    let id = Uuid::deserialize(d)?;
    if id.is_nil() {
        return Err(serde::de::Error::custom("nil operation ID"));
    }
    Ok(Some(id))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Prompt {
    // Only the local queue worker can construct a delivery authorization.
    #[serde(skip)]
    delivery: Option<Arc<Delivery>>,
    // Editor preconditions belong to the origin and never cross a mesh link.
    #[serde(default, deserialize_with = "bindings::present", skip_serializing)]
    binding: Option<String>,
    #[serde(default, deserialize_with = "bindings::present", skip_serializing)]
    project: Option<String>,
    thread: String,
    text: String,
    #[serde(
        default,
        deserialize_with = "present_id",
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) operation_id: Option<Uuid>,
}

#[derive(Deserialize, Serialize, PartialEq)]
pub(super) struct Receipt {
    thread: String,
    state: String,
    #[serde(
        default,
        deserialize_with = "present_id",
        skip_serializing_if = "Option::is_none"
    )]
    operation_id: Option<Uuid>,
}

impl Prompt {
    fn receipt(&self, operation: Operation) -> Result<Receipt, Error> {
        let state = match operation {
            Operation::Compose => "draft",
            Operation::Submit => "queued",
            _ => return Err(Error::Forbidden),
        };
        Ok(Receipt {
            thread: self.thread.clone(),
            state: state.into(),
            operation_id: self.operation_id,
        })
    }

    // Hash an unambiguous tuple, including the UUID so identical prompts
    // under independent IDs do not leave identical fingerprints. Relay and
    // execution records have separate domains, even after reconfiguration.
    fn binding(
        &self,
        operation: Operation,
        execution: Option<Uuid>,
        session: &str,
        local: bool,
    ) -> Option<Binding> {
        let id = self.operation_id?;
        let bytes = serde_json::to_vec(&(
            "orbmux.prompt.v1",
            local,
            id,
            operation,
            execution,
            &self.thread,
            session,
            &self.text,
        ))
        .expect("serializable prompt fields");
        Some(Binding {
            id,
            fingerprint: Sha256::digest(bytes).into(),
        })
    }

    // Reserve the ID only once the next hop has confirmed its identity,
    // support for IDs and permission. This is not a delivery receipt.
    pub(super) async fn reserve(
        &self,
        host: &Arc<Runtime>,
        operation: Operation,
        destination: Uuid,
        session: &str,
    ) -> Result<(), Error> {
        if let Some(delivery) = &self.delivery {
            let host = host.clone();
            let delivery = delivery.clone();
            let session = session.to_owned();
            return blocking(move || delivery.claim(&host, destination, &session)).await?;
        }
        let Some(key) = self.binding(operation, Some(destination), session, false) else {
            return Ok(());
        };
        let host = host.clone();
        blocking(move || {
            let mut threads = host.lock();
            if !key.recorded(&threads.store)? {
                threads
                    .store
                    .bind_prompt(key.id, key.fingerprint)
                    .map_err(|_| Error::Internal)?;
            }
            Ok(())
        })
        .await?
    }
}

struct Binding {
    id: Uuid,
    fingerprint: [u8; 32],
}

impl Binding {
    fn recorded(&self, store: &Store) -> Result<bool, Error> {
        if store.data.offline_queue.contains_key(&self.id) {
            return Err(Error::OperationConflict);
        }
        match store.data.prompt_operations.get(&self.id) {
            None => Ok(false),
            Some(saved) if saved == &self.fingerprint => Ok(true),
            Some(_) => Err(Error::OperationConflict),
        }
    }
}

fn execute(
    host: &Runtime,
    headers: &HeaderMap,
    operation: Operation,
    prompt: Prompt,
    guard: Option<bindings::Guard>,
) -> Result<Receipt, Error> {
    let access = check_access(
        host,
        bearer_token(headers).ok_or(Error::Unauthorized)?,
        operation,
    )?;
    let mut threads = targeted::target(host, &access, headers, &prompt.thread)?;
    let store = &mut threads.store;
    let state = store
        .data
        .thread(&prompt.thread)
        .map_err(|_| Error::Unavailable)?;
    let session = format!(
        "{}/{}",
        state.context.session_host, state.context.session_id
    );
    if let Some(guard) = guard {
        guard.verify(host, store, &prompt.thread, &session, None)?;
    }
    let binding = prompt.binding(
        operation,
        host.config.mesh.as_ref().map(|m| m.id),
        &session,
        true,
    );
    let receipt = prompt.receipt(operation)?;
    // Reauthorize and check the current target before looking up a receipt.
    // Replaying an accepted operation must not touch the current draft or
    // depend on whether the original turn is now busy, stopped or finished.
    if let Some(key) = &binding
        && key.recorded(store)?
    {
        return Ok(receipt);
    }
    if state.draft.is_some()
        || !state.inbox.is_empty()
        || state.active.is_some()
        || state.turns.last().is_some_and(|t| t.outcome.is_none())
        || state.needs_you.is_some()
        || operator_summary(state).pending_request.is_some()
        || state.result_id != state.accepted_current_result()
    {
        return Err(Error::Conflict);
    }
    let change = |state: &mut Thread| match operation {
        Operation::Compose => {
            state.draft = Some(prompt.text);
            Ok(())
        }
        Operation::Submit => state.control(Control::FollowUp { text: prompt.text }),
        _ => unreachable!("checked prompt operation"),
    };
    match binding {
        Some(key) => store.edit_prompt(&prompt.thread, key.id, key.fingerprint, change),
        None => store.edit_thread(&prompt.thread, change),
    }
    .map_err(|_| Error::Internal)?;
    Ok(receipt)
}

async fn relay(
    host: Arc<Runtime>,
    headers: HeaderMap,
    operation: Operation,
    prompt: Prompt,
    guard: Option<bindings::Guard>,
) -> Result<Receipt, Error> {
    let expected = prompt.receipt(operation)?;

    let mut previous = None;
    loop {
        // Refresh authorization and route visibility for every attempt.
        // Never hold the thread lock across a network request.
        let hop = {
            let host = host.clone();
            let headers = headers.clone();
            let thread = prompt.thread.clone();
            let delivery = prompt.delivery.clone();
            blocking(move || {
                let access = match delivery {
                    Some(delivery) => delivery.authorize(&host)?,
                    None => {
                        let token = bearer_token(&headers).ok_or(Error::Unauthorized)?;
                        check_access(&host, token, operation)?
                    }
                };
                routing::plan(&host, &access, &headers, &thread, previous.as_ref())
            })
            .await??
        };
        let result = hop
            .forward::<Receipt>(
                &host,
                operation,
                &prompt.thread,
                Some(&prompt),
                guard.as_ref(),
            )
            .await;
        match result {
            Ok(receipt) if receipt == expected => return Ok(receipt),
            Ok(_) => return Err(Error::RouteUnavailable),
            Err(Error::LinkLost)
                if prompt.operation_id.is_some() && hop.origin && !hop.alternate =>
            {
                if let Some(delivery) = &prompt.delivery {
                    delivery.lost_reply();
                }
                previous = Some(hop);
            }
            Err(error) => return Err(error),
        }
    }
}

pub(super) async fn submit_queued(
    host: Arc<Runtime>,
    delivery: Arc<Delivery>,
    thread: String,
    text: String,
    id: Uuid,
) -> Result<(), Error> {
    let prompt = Prompt {
        binding: None,
        project: None,
        thread,
        text,
        operation_id: Some(id),
        delivery: Some(delivery),
    };
    relay(host, HeaderMap::new(), Operation::Submit, prompt, None)
        .await
        .map(|_| ())
}

pub(super) async fn prompt(
    State(host): State<Arc<Runtime>>,
    Extension(operation): Extension<Operation>,
    Extension(access): Extension<Access>,
    headers: HeaderMap,
    body: Result<Json<Prompt>, JsonRejection>,
) -> Result<Json<Success<Receipt>>, Error> {
    let Json(mut prompt) = body.map_err(|_| Error::InvalidRequest)?;
    check_text(&prompt.text).map_err(|_| Error::InvalidRequest)?;
    let guard = bindings::Guard::parse(
        &access,
        &prompt.thread,
        prompt.binding.take(),
        prompt.project.take(),
    )?;
    // Authorization is repeated after the body upload in both branches.
    let data = if address_parts(&prompt.thread)
        .map_err(|_| Error::InvalidRequest)?
        .0
        == host.config.host()
    {
        blocking(move || execute(&host, &headers, operation, prompt, guard)).await??
    } else {
        relay(host, headers, operation, prompt, guard).await?
    };
    Ok(Json(Success {
        version: VERSION,
        data,
    }))
}
