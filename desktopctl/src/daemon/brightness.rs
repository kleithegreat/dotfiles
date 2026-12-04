//! Owns dim/restore state in memory and serializes hardware writes. A second
//! dim while dimmed is a no-op (the original level is preserved); restore
//! cancels an in-flight ramp before restoring.

use crate::{
    brightness,
    daemon::{lock_mutex, server::Events},
};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone)]
pub struct BrightnessController {
    inner: Arc<Inner>,
    events: Events,
}

struct Inner {
    /// Serializes every hardware write, dim ramps included.
    op: Mutex<Saved>,
    /// Breaks a dim ramp between steps so restore never waits the full ramp.
    abort_dim: AtomicBool,
}

type Saved = HashMap<String, brightness::SavedLevel>;

impl BrightnessController {
    pub fn new(events: Events) -> Self {
        Self {
            inner: Arc::new(Inner {
                op: Mutex::new(HashMap::new()),
                abort_dim: AtomicBool::new(false),
            }),
            events,
        }
    }

    pub fn status(&self) -> crate::Result<Value> {
        brightness::status_json()
    }

    pub fn set(&self, device: Option<&str>, percent: u16) -> crate::Result<Value> {
        self.apply(device, false, || brightness::set_core(device, percent))
    }

    pub fn step(&self, device: Option<&str>, direction: f64) -> crate::Result<Value> {
        self.apply(device, true, || brightness::step_core(device, direction))
    }

    fn apply(
        &self,
        device: Option<&str>,
        osd: bool,
        op: impl FnOnce() -> crate::Result<Value>,
    ) -> crate::Result<Value> {
        self.inner.abort_dim.store(true, Ordering::Relaxed);
        let key = brightness::resolve_device_key(device)?;
        let device_status = {
            let mut saved = lock_mutex(&self.inner.op, "brightness controller")?;
            saved.remove(&key);
            op()?
        };
        self.publish(&device_status, osd);
        Ok(serde_json::json!({ "devices": [device_status] }))
    }

    pub fn dim(&self, device: Option<&str>) -> crate::Result<Value> {
        let key = brightness::resolve_device_key(device)?;

        let mut saved = lock_mutex(&self.inner.op, "brightness controller")?;
        // Cleared only under the lock: before it, this would cancel a restore's abort of the running ramp.
        self.inner.abort_dim.store(false, Ordering::Relaxed);
        if saved.contains_key(&key) {
            return Ok(serde_json::json!({}));
        }
        let level = brightness::dim_core(device, &self.inner.abort_dim)?;
        saved.insert(key, level);
        Ok(serde_json::json!({}))
    }

    pub fn restore(&self, device: Option<&str>) -> crate::Result<Value> {
        // Break any in-flight ramp: it holds the op mutex and checks this flag between steps.
        self.inner.abort_dim.store(true, Ordering::Relaxed);
        let key = brightness::resolve_device_key(device)?;

        let restored = {
            let mut saved = lock_mutex(&self.inner.op, "brightness controller")?;
            match saved.remove(&key) {
                Some(level) => Some(brightness::restore_saved(&level)?),
                // Nothing saved: restore is idempotent, not an error.
                None => None,
            }
        };

        if let Some(device_status) = restored {
            self.publish(&device_status, false);
        }
        Ok(serde_json::json!({}))
    }

    fn publish(&self, device_status: &Value, osd: bool) {
        self.events.publish(
            "brightness.changed",
            serde_json::json!({ "devices": [device_status], "osd": osd }),
        );
    }
}
