//! The one gate on assistants (spec 107, FR-041, research R10).
//!
//! The consent page, the token endpoint and every tool call ask
//! [`may_connect`] and nothing else. In version 1 the answer is the
//! operator's switch (`feature.ai_assistants`) and the account's standing.
//! A later supporter or entitlement check (the owner's stated direction:
//! assistants add storage, and supporters may carry it) replaces the body of
//! [`may_connect`] and nothing else.

use uuid::Uuid;

use crate::settings::features::{AI_ASSISTANTS, flag_on};
use crate::state::AppState;

/// Why a person may not connect an assistant, in words the consent page and
/// a refused call can show as they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    SwitchedOff,
    AccountDisabled,
}

impl Refusal {
    pub fn message(&self) -> &'static str {
        match self {
            Refusal::SwitchedOff => "assistants are switched off on this instance",
            Refusal::AccountDisabled => "this account is disabled",
        }
    }
}

/// The decision, apart from where its two facts come from.
pub fn decide(switched_on: bool, account_disabled: bool) -> Result<(), Refusal> {
    if !switched_on {
        return Err(Refusal::SwitchedOff);
    }
    if account_disabled {
        return Err(Refusal::AccountDisabled);
    }
    Ok(())
}

/// Whether this person may connect, or keep using, an assistant.
///
/// `Err(String)` only when the database cannot be reached.
pub async fn may_connect(state: &AppState, user_id: Uuid) -> Result<Result<(), Refusal>, String> {
    may_connect_given(state, user_id, None).await
}

/// [`may_connect`], with the switch's value given rather than read when
/// `switch` is `Some`: the switch is instance-wide, so a test that turned
/// it on would race every other test reading it.
pub async fn may_connect_given(
    state: &AppState,
    user_id: Uuid,
    switch: Option<bool>,
) -> Result<Result<(), Refusal>, String> {
    let switched_on = match switch {
        Some(on) => on,
        None => flag_on(state, AI_ASSISTANTS).await?,
    };
    if !switched_on {
        return Ok(Err(Refusal::SwitchedOff));
    }
    let disabled = crate::moderation::standing::standing_of(state, user_id)
        .await?
        .disabled;
    Ok(decide(switched_on, disabled))
}

#[cfg(test)]
#[path = "access_tests.rs"]
mod tests;
