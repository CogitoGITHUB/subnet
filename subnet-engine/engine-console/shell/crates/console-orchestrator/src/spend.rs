//! Spend: what a run has used of its budget, and the cap that stops it.
//!
//! Why: at scale the expensive thing is many agents on paid models at once,
//! and a cap must be checked before the next call, not after the bill -
//! nasiko and adk-rust both put a spend cap in front of the agent for this
//! reason. Amounts are whole units (the caller picks cents or tokens), so no
//! float ever touches money.
//! This is N7 of plan.run.
//! Called by: cli.rs, and the supervisor later.

use runfile::data::json::{json_object, JsonNumber, JsonValue};

use crate::error::{Error, Result};
use crate::store::Store;

/// The record kind of one budget.
pub const BUDGET: &str = "budget";
/// The record kind of one routing choice.
pub const ROUTE: &str = "route";

/// Starts a budget (or resets one) with `cap` units and nothing spent.
pub fn open(store: &mut dyn Store, name: &str, cap: u64) -> Result<()> {
    put(store, name, cap, 0)
}

/// Adds `amount` to what was spent and gives back what is left.
///
/// Spending past the cap is recorded, not hidden, so the ledger and the
/// budget agree; [`over`] then says the cap was crossed.
pub fn charge(store: &mut dyn Store, name: &str, amount: u64) -> Result<u64> {
    let (cap, spent) = read(store, name)?;
    let spent = spent.saturating_add(amount);
    put(store, name, cap, spent)?;
    Ok(cap.saturating_sub(spent))
}

/// Whether the next call may run: something is left of the cap. A budget that
/// was never opened has no cap to enforce, so it may spend.
pub fn may_spend(store: &dyn Store, name: &str) -> bool {
    match read(store, name) {
        Ok((cap, spent)) => spent < cap,
        Err(_) => true,
    }
}

/// What is left of the cap, or None when there is no budget.
pub fn remaining(store: &dyn Store, name: &str) -> Option<u64> {
    read(store, name).ok().map(|(cap, spent)| cap.saturating_sub(spent))
}

/// Whether the cap was crossed.
pub fn over(store: &dyn Store, name: &str) -> bool {
    read(store, name)
        .map(|(cap, spent)| spent >= cap)
        .unwrap_or(false)
}

/// Points one role at one backend, replacing an earlier choice.
pub fn route(store: &mut dyn Store, role: &str, backend: &str) -> Result<()> {
    store.put(
        ROUTE,
        role,
        JsonValue::Object(json_object(vec![(
            String::from("backend"),
            JsonValue::String(backend.to_string()),
        )])),
    )
}

/// The backend one role goes to, or None when it was never set.
pub fn route_of<'a>(store: &'a dyn Store, role: &str) -> Option<&'a str> {
    store
        .get(ROUTE, role)
        .and_then(|record| record.as_object())
        .and_then(|o| o.get("backend"))
        .and_then(|v| v.as_str())
}

/// The backend a role resolves to: its own choice, else the `*` default.
pub fn resolve<'a>(store: &'a dyn Store, role: &str) -> Option<&'a str> {
    route_of(store, role).or_else(|| route_of(store, "*"))
}

/// Every routing choice, by role, sorted.
pub fn routes(store: &dyn Store) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = store
        .all(ROUTE)
        .into_iter()
        .filter_map(|(role, record)| {
            let backend = record
                .as_object()
                .and_then(|o| o.get("backend"))
                .and_then(|v| v.as_str())?;
            Some((role.to_string(), backend.to_string()))
        })
        .collect();
    out.sort();
    out
}

/// The cap and what was spent; refuses an unknown budget.
fn read(store: &dyn Store, name: &str) -> Result<(u64, u64)> {
    let record = store.get(BUDGET, name).ok_or_else(|| {
        Error::new(
            "orchestrator.not-found",
            format!("no budget {name}; open it first"),
        )
    })?;
    let cap = number(record, "cap").unwrap_or(0);
    let spent = number(record, "spent").unwrap_or(0);
    Ok((cap, spent))
}

fn put(store: &mut dyn Store, name: &str, cap: u64, spent: u64) -> Result<()> {
    store.put(
        BUDGET,
        name,
        JsonValue::Object(json_object(vec![
            (String::from("cap"), JsonValue::Number(JsonNumber::Integer(cap as i128))),
            (String::from("spent"), JsonValue::Number(JsonNumber::Integer(spent as i128))),
        ])),
    )
}

fn number(value: &JsonValue, name: &str) -> Option<u64> {
    match value.as_object()?.get(name)? {
        JsonValue::Number(JsonNumber::Integer(n)) if *n >= 0 => Some(*n as u64),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::FileStore;

    fn temp_store() -> FileStore {
        FileStore::open(crate::store::temp_root("spend")).unwrap()
    }

    #[test]
    fn the_cap_stops_spending_and_says_how_much_is_left() {
        let mut store = temp_store();
        open(&mut store, "day", 100).unwrap();
        assert_eq!(remaining(&store, "day"), Some(100));
        assert_eq!(charge(&mut store, "day", 60).unwrap(), 40);
        assert!(may_spend(&store, "day"));
        assert_eq!(charge(&mut store, "day", 50).unwrap(), 0);
        assert!(!may_spend(&store, "day"));
        assert!(over(&store, "day"));
    }

    #[test]
    fn a_budget_that_was_never_opened_has_no_cap() {
        let store = temp_store();
        assert!(may_spend(&store, "unopened"));
        assert!(!over(&store, "unopened"));
        let mut store = store;
        let error = charge(&mut store, "unopened", 1).unwrap_err();
        assert_eq!(error.code, "orchestrator.not-found");
    }
}
