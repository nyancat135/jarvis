use serde::Serialize;
use tokio::sync::broadcast;

/// Fan-out channel for HUD events (activity, messages, voice state, ...).
/// Every message is a pre-serialized JSON string, exactly like the Node backend.
#[derive(Clone, Debug)]
pub struct Events {
    tx: broadcast::Sender<String>,
}

impl Events {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(512);
        Events { tx }
    }

    pub fn broadcast(&self, event: impl Serialize) {
        if let Ok(payload) = serde_json::to_string(&event) {
            let _ = self.tx.send(payload);
        }
    }

    pub fn broadcast_raw(&self, payload: String) {
        let _ = self.tx.send(payload);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<String> {
        self.tx.subscribe()
    }
}

impl Default for Events {
    fn default() -> Self {
        Self::new()
    }
}
