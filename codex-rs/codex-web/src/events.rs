//! Event types for web server
//!
//! Wraps internal EventMsg with envelope metadata for web clients.

use codex_protocol::protocol::EventMsg;
use serde::Serialize;
use std::sync::RwLock;

/// Event envelope wrapping EventMsg with metadata
#[derive(Debug, Clone, Serialize)]
pub struct WebEventEnvelope {
    /// Monotonic sequence number for ordering
    pub seq: u64,
    /// Timestamp (milliseconds since Unix epoch)
    pub ts: u64,
    /// Session ID
    pub session_id: String,
    /// Event payload - the actual EventMsg
    #[serde(flatten)]
    pub event: EventMsg,
}

impl WebEventEnvelope {
    /// Create a new envelope wrapping an EventMsg
    pub fn new(seq: u64, session_id: String, event: EventMsg) -> Self {
        use std::time::SystemTime;
        use std::time::UNIX_EPOCH;

        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);

        Self {
            seq,
            ts,
            session_id,
            event,
        }
    }
}

/// Type alias for WebSocket broadcasting
pub type ServerEvent = WebEventEnvelope;

/// Simple ring buffer for event storage
pub struct EventLog {
    events: RwLock<Vec<ServerEvent>>,
    capacity: usize,
}

impl EventLog {
    pub fn new(capacity: usize) -> Self {
        Self {
            events: RwLock::new(Vec::with_capacity(capacity)),
            capacity,
        }
    }

    /// Add an event to the log
    pub fn push(&self, event: ServerEvent) {
        let mut events = self.events.write().unwrap_or_else(|err| {
            log::warn!("Event log lock poisoned: {err:?}");
            err.into_inner()
        });
        if events.len() >= self.capacity {
            events.remove(0);
        }
        events.push(event);
    }

    /// Get all events since a given sequence number
    pub fn get_since(&self, since_seq: u64) -> Vec<ServerEvent> {
        let events = self.events.read().unwrap_or_else(|err| {
            log::warn!("Event log lock poisoned: {err:?}");
            err.into_inner()
        });
        events
            .iter()
            .filter(|e| e.seq > since_seq)
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codex_protocol::protocol::AgentMessageDeltaEvent;

    #[test]
    fn test_envelope_serialization_format() {
        let event = EventMsg::AgentMessageDelta(AgentMessageDeltaEvent {
            delta: "Hello".to_string(),
        });
        let envelope = WebEventEnvelope {
            seq: 1,
            ts: 1234567890,
            session_id: "test-session".to_string(),
            event,
        };

        let json = serde_json::to_string(&envelope).unwrap();
        println!("Serialized: {}", json);

        // Verify the structure - type should be at top level due to flatten
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["seq"], 1);
        assert_eq!(parsed["ts"], 1234567890);
        assert_eq!(parsed["session_id"], "test-session");
        assert_eq!(parsed["type"], "agent_message_delta");
        assert_eq!(parsed["delta"], "Hello");
    }
}
