//! Event wrapping for web clients
//!
//! Wraps EventMsg in an envelope with metadata (seq, ts, session_id).
//! No filtering - all events are passed through to the client.

use codex_protocol::protocol::EventMsg;

use crate::events::WebEventEnvelope;

/// Wrap an EventMsg in a WebEventEnvelope for broadcast.
///
/// All events are passed through - the web client decides what to display.
pub fn wrap_event_msg(msg: &EventMsg, session_id: &str, seq: &mut u64) -> WebEventEnvelope {
    *seq += 1;
    WebEventEnvelope::new(*seq, session_id.to_string(), msg.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use codex_protocol::ConversationId;
    use codex_protocol::protocol::AgentMessageDeltaEvent;
    use codex_protocol::protocol::AskForApproval;
    use codex_protocol::protocol::SandboxPolicy;
    use codex_protocol::protocol::SessionConfiguredEvent;
    use std::path::PathBuf;

    #[test]
    fn test_session_configured_wrapped() {
        let msg = EventMsg::SessionConfigured(SessionConfiguredEvent {
            session_id: ConversationId::new(),
            model: "test-model".to_string(),
            model_provider_id: "test-provider".to_string(),
            approval_policy: AskForApproval::Never,
            sandbox_policy: SandboxPolicy::ReadOnly,
            cwd: PathBuf::from("/home/user/project"),
            reasoning_effort: None,
            history_log_id: 0,
            history_entry_count: 0,
            initial_messages: None,
            rollout_path: PathBuf::from("/tmp/rollout.json"),
        });

        let mut seq = 0;
        let envelope = wrap_event_msg(&msg, "test-session", &mut seq);

        assert_eq!(envelope.seq, 1);
        assert_eq!(envelope.session_id, "test-session");
    }

    #[test]
    fn test_agent_message_delta_wrapped() {
        let msg = EventMsg::AgentMessageDelta(AgentMessageDeltaEvent {
            delta: "Hello, world!".to_string(),
        });

        let mut seq = 0;
        let envelope = wrap_event_msg(&msg, "test-session", &mut seq);

        assert_eq!(envelope.seq, 1);
    }

    #[test]
    fn test_sequence_increments() {
        let msg = EventMsg::AgentMessageDelta(AgentMessageDeltaEvent {
            delta: "test".to_string(),
        });

        let mut seq = 0;
        let e1 = wrap_event_msg(&msg, "test", &mut seq);
        let e2 = wrap_event_msg(&msg, "test", &mut seq);
        let e3 = wrap_event_msg(&msg, "test", &mut seq);

        assert_eq!(e1.seq, 1);
        assert_eq!(e2.seq, 2);
        assert_eq!(e3.seq, 3);
    }
}
