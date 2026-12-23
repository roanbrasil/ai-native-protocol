//! Experimental host-side model for a single authorized, fixed-price offer.
use crate::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Offer {
    pub id: String,
    pub agent: String,
    pub request_id: String,
    pub capability: String,
    pub usd_cents: u64,
    pub duration_ms: u64,
    pub expires_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Accept,
    Cancel,
    ConfirmCancellation,
    Complete,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub sequence: u64,
    pub request_id: String,
    pub offer_id: String,
    pub actor: String,
    pub at: u64,
    pub action: Action,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Offered,
    Accepted,
    CancellationRequested,
    Cancelled,
    Completed,
    Expired,
}

#[derive(Debug)]
pub struct Round {
    offer: Offer,
    buyer: String,
    budget: u64,
    state: State,
    events: Vec<Event>,
}
impl Offer {
    pub(crate) fn validate(&self) -> Result<()> {
        if [&self.id, &self.request_id, &self.agent, &self.capability]
            .iter()
            .any(|v| {
                v.is_empty() || v.len() > 256 || v.trim() != **v || v.chars().any(char::is_control)
            })
            || self.duration_ms == 0
            || self.expires_at == 0
        {
            return Err("invalid_offer");
        }
        Ok(())
    }
}
impl Round {
    pub fn new(offer: Offer, buyer: String, budget: u64) -> Result<Self> {
        offer.validate()?;
        if buyer.is_empty()
            || buyer.len() > 256
            || buyer.trim() != buyer
            || buyer.chars().any(char::is_control)
            || buyer == offer.agent
        {
            return Err("invalid_offer");
        }
        Ok(Self {
            offer,
            buyer,
            budget,
            state: State::Offered,
            events: vec![],
        })
    }
    pub fn state(&self) -> State {
        self.state
    }
    pub fn committed_cents(&self) -> u64 {
        match self.state {
            State::Accepted | State::CancellationRequested | State::Completed => {
                self.offer.usd_cents
            }
            _ => 0,
        }
    }
    pub fn history(&self) -> &[Event] {
        &self.events
    }
    /// Apply trusted, ordered host events. True means recorded. Only dispatch after a transition into Accepted.
    pub fn apply(&mut self, event: Event) -> Result<bool> {
        if let Some(old) = self
            .events
            .iter()
            .find(|old| old.sequence == event.sequence)
        {
            return if old == &event {
                Ok(false)
            } else {
                Err("conflicting_retry")
            };
        }
        if event.sequence != self.events.len() as u64 + 1
            || event.offer_id != self.offer.id
            || event.request_id != self.offer.request_id
            || self.events.last().is_some_and(|e| event.at < e.at)
        {
            return Err("invalid_order_or_scope");
        }
        let signer = match event.action {
            Action::Accept | Action::Cancel => &self.buyer,
            _ => &self.offer.agent,
        };
        if &event.actor != signer {
            return Err("wrong_actor");
        }
        use State::*;
        self.state = match (self.state, event.action) {
            (Offered, Action::Accept | Action::Cancel) if event.at >= self.offer.expires_at => {
                Expired
            }
            (Offered, Action::Accept) if self.offer.usd_cents > self.budget => {
                return Err("budget_exceeded")
            }
            (Offered, Action::Accept) => Accepted,
            (Offered, Action::Cancel) | (CancellationRequested, Action::ConfirmCancellation) => {
                Cancelled
            }
            (Accepted, Action::Cancel) => CancellationRequested,
            (Accepted | CancellationRequested, Action::Complete) => Completed,
            _ => return Err("invalid_transition"),
        };
        self.events.push(event);
        Ok(true)
    }
}
