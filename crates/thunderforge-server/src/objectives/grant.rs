//! Granting and revoking rewards (spec 106 R7, R8; Q3 A).
//!
//! A grant is one transaction that checks, applies and records: the items
//! go into the inventories, the amounts onto the sheets, and the grant, its
//! receipts, the log step and the world events are written with them. A
//! failure anywhere rolls all of it back and the Game Master is told why.
//! A boon or written reward is recorded against each recipient and applied
//! to nothing (FR-022).
//!
//! Revoking takes back what is still there, never below zero, and records
//! per recipient what it could not take back (FR-024): an item given away
//! since, gold already spent.

use uuid::Uuid;

use crate::objectives::models::{Grant, Receipt};
use crate::objectives::rewards::Kind;

/// The writes, through sqlx.
#[path = "grant_pg.rs"]
mod pg;
pub use pg::*;

/// How an amount reaches several characters (FR-020).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Share {
    Each,
    Shared,
}

impl Share {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Share::Each => "each",
            Share::Shared => "shared",
        }
    }
}

/// What the Game Master asks to grant.
#[derive(Debug, Clone)]
pub struct GrantDraft {
    pub world_id: Uuid,
    pub planned_reward_id: Option<Uuid>,
    pub objective_id: Option<Uuid>,
    pub task_id: Option<Uuid>,
    pub kind: Option<Kind>,
    pub item_id: Option<Uuid>,
    pub amount: Option<i32>,
    pub unit: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
    pub actor_ids: Vec<Uuid>,
    pub share: Share,
}

/// The split of `amount` among `n` recipients, in the order listed: each
/// gets the amount, or shared, the amount divided with the remainder one
/// each to the first (R7).
pub fn split(amount: i32, n: usize, share: Share) -> Vec<i32> {
    if n == 0 {
        return Vec::new();
    }
    match share {
        Share::Each => vec![amount; n],
        Share::Shared => {
            let base = amount / n as i32;
            let rest = (amount % n as i32) as usize;
            (0..n).map(|i| base + i32::from(i < rest)).collect()
        }
    }
}

/// The number at a dotted `path` in a sheet blob; absent reads as zero.
fn number_at(value: &serde_json::Value, path: &str) -> i64 {
    path.split('.')
        .try_fold(value, |node, part| node.get(part))
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
        .unwrap_or(0)
}

/// `value` with `n` at `path`, making the objects on the way.
fn with_number(mut value: serde_json::Value, path: &str, n: i64) -> serde_json::Value {
    if !value.is_object() {
        value = serde_json::json!({});
    }
    let parts: Vec<&str> = path.split('.').collect();
    let mut node = &mut value;
    for part in &parts[..parts.len() - 1] {
        let map = node.as_object_mut().expect("an object");
        let next = map
            .entry(part.to_string())
            .or_insert_with(|| serde_json::json!({}));
        if !next.is_object() {
            *next = serde_json::json!({});
        }
        node = next;
    }
    node.as_object_mut()
        .expect("an object")
        .insert(parts[parts.len() - 1].to_string(), serde_json::json!(n));
    value
}

/// One line for the log: "30 Gold pieces, shared", "Ring of Warmth".
pub fn describe(grant: &Grant) -> String {
    let amount = grant.amount.unwrap_or(0);
    let what = match Kind::from_db(&grant.kind) {
        Some(Kind::Item) => {
            let name = grant.item_name.clone().unwrap_or_default();
            if amount > 1 {
                format!("{amount} × {name}")
            } else {
                name
            }
        }
        Some(Kind::Currency) | Some(Kind::Advancement) => format!(
            "{amount} {}",
            grant
                .unit_label
                .clone()
                .or(grant.unit.clone())
                .unwrap_or_default()
        ),
        Some(Kind::Boon) => grant.title.clone().unwrap_or_default(),
        _ => grant.body.clone().unwrap_or_default(),
    };
    if grant.share == "shared" {
        format!("{what}, shared")
    } else {
        what
    }
}

/// A grant and what it changed.
#[derive(Debug, Clone)]
pub struct Granted {
    pub grant: Grant,
    pub receipts: Vec<Receipt>,
}

#[cfg(test)]
#[path = "grant_tests.rs"]
mod grant_tests;
