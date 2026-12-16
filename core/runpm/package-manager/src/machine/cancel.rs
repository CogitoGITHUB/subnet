//! cancel.rs -- semaphore cancel sources shared by CLI, jobs and tests.
//! Firing is posting to a semaphore: extra posts are harmless, delivery is
//! synchronous, and nothing here involves a clock (D-015).

use std::sync::{Arc, Condvar, Mutex};

// ---------------------------------------------------------------------------
// Sources

/// The event half of a cancel source: waitable until triggered.
#[derive(Clone)]
pub struct CancelEvent {
    state: Arc<(Mutex<bool>, Condvar)>,
}

impl CancelEvent {
    /// Block until the source is triggered. Repeat waits return immediately.
    pub fn wait(&self) {
        let (fired, cvar) = &*self.state;
        let mut fired = fired.lock().unwrap();
        while !*fired {
            fired = cvar.wait(fired).unwrap();
        }
    }

    /// Non-blocking check: whether the source has been triggered.
    pub fn ready(&self) -> bool {
        *self.state.0.lock().unwrap()
    }
}

/// -> (event, trigger!), fresh source; trigger posts, repeat posts harmless
pub fn make_cancel_source() -> (CancelEvent, impl Fn() + Send + Sync + Clone) {
    let state = Arc::new((Mutex::new(false), Condvar::new()));
    let event = CancelEvent {
        state: Arc::clone(&state),
    };
    let trigger = move || {
        let (fired, cvar) = &*state;
        let mut fired = fired.lock().unwrap();
        *fired = true;
        cvar.notify_all();
    };
    (event, trigger)
}

// ---------------------------------------------------------------------------
