//! Serializes hypr override mutations (input runtime settings,
//! display layout) so two writers can never interleave a read-modify-write.
//! The operations are sub-second, so a plain mutex held across each one is
//! fine — unlike theme applies.

use crate::{
    daemon::{
        lock_mutex,
        monitors::{SharedPanelHz, refresh_panel_hz},
        server::Events,
    },
    displays, hypr,
};
use serde_json::Value;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct HyprController {
    lock: Arc<Mutex<()>>,
    panel_hz: SharedPanelHz,
    events: Events,
}

impl HyprController {
    pub fn new(events: Events, panel_hz: SharedPanelHz) -> Self {
        Self {
            lock: Arc::new(Mutex::new(())),
            panel_hz,
            events,
        }
    }

    pub fn input_status(&self) -> crate::Result<Value> {
        let state = hypr::load_effective_input_state()?;
        Ok(serde_json::to_value(state)?)
    }

    pub fn input_set(&self, key: &str, value: &str) -> crate::Result<Value> {
        let state = {
            let _guard = lock_mutex(&self.lock, "hypr controller")?;
            let setting = hypr::InputSetting::parse(key)?;
            hypr::set_input_value(setting, value)?
        };

        let state = serde_json::to_value(state)?;
        self.events.publish("hypr_input.changed", state.clone());
        Ok(serde_json::json!({ "state": state }))
    }

    pub fn monitors_status(&self) -> crate::Result<Value> {
        Ok(serde_json::to_value(displays::status()?)?)
    }

    pub fn monitors_primary(&self, selector: &str) -> crate::Result<Value> {
        let status = {
            let _guard = lock_mutex(&self.lock, "hypr controller")?;
            displays::set_primary(selector)?
        };
        self.publish_monitors(status)
    }

    pub fn monitors_layout(&self, outputs: &Value) -> crate::Result<Value> {
        let status = {
            let _guard = lock_mutex(&self.lock, "hypr controller")?;
            let status = displays::save_layout(serde_json::from_value(outputs.clone())?)?;
            refresh_panel_hz(&self.panel_hz);
            status
        };
        self.publish_monitors(status)
    }

    /// Reconciling publishes as well: a monitor coming or going can change the
    /// effective primary without anyone having asked for a change.
    pub fn monitors_reconcile(&self) -> crate::Result<Value> {
        let status = {
            let _guard = lock_mutex(&self.lock, "hypr controller")?;
            let status = displays::reconcile()?;
            refresh_panel_hz(&self.panel_hz);
            status
        };
        self.publish_monitors(status)
    }

    fn publish_monitors(&self, status: displays::DisplayStatus) -> crate::Result<Value> {
        let status = serde_json::to_value(status)?;
        self.events.publish("hypr_monitors.changed", status.clone());
        Ok(status)
    }
}
