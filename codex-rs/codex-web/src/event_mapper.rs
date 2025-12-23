//! Event mapping from internal protocol events to web events
//!
//! Maps the rich internal `EventMsg` (~40 variants) to the simplified
//! web `Event` (~12 variants) suitable for mobile clients.

use codex_protocol::protocol::EventMsg;

use crate::events::Event;
use crate::events::EventEnvelope;
use crate::events::RedactedParams;

/// Map an internal EventMsg to a web Event, if applicable.
///
/// Returns `None` for internal-only events that shouldn't be broadcast
/// to web clients.
pub fn map_event_msg(msg: &EventMsg, session_id: &str, seq: &mut u64) -> Option<EventEnvelope> {
    let event = match msg {
        // Session events
        EventMsg::SessionConfigured(e) => Some(Event::SessionStarted {
            workspace: e.cwd.display().to_string(),
        }),

        // Agent thinking/reasoning streaming
        EventMsg::AgentReasoningDelta(e) => Some(Event::ThinkingChunk {
            content: e.delta.clone(),
        }),

        // Agent response streaming
        EventMsg::AgentMessageDelta(e) => Some(Event::ResponseChunk {
            content: e.delta.clone(),
        }),

        // Task completion
        EventMsg::TaskComplete(_) => Some(Event::ResponseComplete),

        // Errors
        EventMsg::Error(e) => Some(Event::Error {
            message: e.message.clone(),
        }),

        // User messages (for syncing across interfaces)
        EventMsg::UserMessage(e) => Some(Event::UserInputSubmitted {
            content: e.message.clone(),
            source: Some("tui".to_string()),
        }),

        // Exec approval requests (tool call proposed)
        EventMsg::ExecApprovalRequest(e) => Some(Event::ToolCallProposed {
            call_id: e.call_id.clone(),
            tool_name: "bash".to_string(),
            params: RedactedParams::bash_command(&e.command, 5),
            proposed_execpolicy_amendment: e.proposed_execpolicy_amendment.clone(),
        }),

        // Patch approval requests (tool call proposed)
        EventMsg::ApplyPatchApprovalRequest(e) => Some(Event::ToolCallProposed {
            call_id: e.call_id.clone(),
            tool_name: "apply_patch".to_string(),
            params: RedactedParams::summary(format!("{} file(s)", e.changes.len())),
            proposed_execpolicy_amendment: None,
        }),

        // Command execution started
        EventMsg::ExecCommandBegin(e) => Some(Event::ToolCallStarted {
            call_id: e.call_id.clone(),
            tool_name: Some("bash".to_string()),
            command: Some(e.command.join(" ")),
        }),

        // Command execution completed
        EventMsg::ExecCommandEnd(e) => {
            // Prefer aggregated_output, fall back to stdout+stderr
            let output = if !e.aggregated_output.is_empty() {
                e.aggregated_output.clone()
            } else if !e.stderr.is_empty() && !e.stdout.is_empty() {
                format!("{}\n{}", e.stdout, e.stderr)
            } else if !e.stderr.is_empty() {
                e.stderr.clone()
            } else {
                e.stdout.clone()
            };

            Some(Event::ToolCallCompleted {
                call_id: e.call_id.clone(),
                success: e.exit_code == 0,
                result_summary: None,
                exit_code: Some(e.exit_code),
                output: truncate_output(&output, 2000),
            })
        }

        // Patch application started
        EventMsg::PatchApplyBegin(e) => Some(Event::ToolCallStarted {
            call_id: e.call_id.clone(),
            tool_name: Some("apply_patch".to_string()),
            command: None,
        }),

        // Patch application completed
        EventMsg::PatchApplyEnd(e) => {
            // Extract file paths for summary
            let files: Vec<String> = e
                .changes
                .keys()
                .take(3)
                .map(|p| p.display().to_string())
                .collect();
            let summary = if e.changes.len() > 3 {
                format!("{} and {} more", files.join(", "), e.changes.len() - 3)
            } else {
                files.join(", ")
            };

            Some(Event::ToolCallCompleted {
                call_id: e.call_id.clone(),
                success: e.success,
                result_summary: Some(summary),
                exit_code: None,
                output: None,
            })
        }

        // Filter out internal-only events
        EventMsg::Warning(_)
        | EventMsg::ContextCompacted(_)
        | EventMsg::TaskStarted(_)
        | EventMsg::TokenCount(_)
        | EventMsg::AgentMessage(_)
        | EventMsg::AgentReasoning(_)
        | EventMsg::AgentReasoningRawContent(_)
        | EventMsg::AgentReasoningRawContentDelta(_)
        | EventMsg::AgentReasoningSectionBreak(_)
        | EventMsg::McpStartupUpdate(_)
        | EventMsg::McpStartupComplete(_)
        | EventMsg::McpToolCallBegin(_)
        | EventMsg::McpToolCallEnd(_)
        | EventMsg::WebSearchBegin(_)
        | EventMsg::WebSearchEnd(_)
        | EventMsg::ExecCommandOutputDelta(_)
        | EventMsg::TerminalInteraction(_)
        | EventMsg::ViewImageToolCall(_)
        | EventMsg::ElicitationRequest(_)
        | EventMsg::DeprecationNotice(_)
        | EventMsg::BackgroundEvent(_)
        | EventMsg::UndoStarted(_)
        | EventMsg::UndoCompleted(_)
        | EventMsg::StreamError(_)
        | EventMsg::TurnDiff(_)
        | EventMsg::GetHistoryEntryResponse(_)
        | EventMsg::McpListToolsResponse(_)
        | EventMsg::ListCustomPromptsResponse(_)
        | EventMsg::ListSkillsResponse(_) => None,

        // Catch-all for any new variants we haven't explicitly handled
        #[allow(unreachable_patterns)]
        _ => None,
    };

    event.map(|e| {
        *seq += 1;
        EventEnvelope::new(*seq, session_id.to_string(), e)
    })
}

/// Truncate output string to max_len, adding "..." if truncated
fn truncate_output(s: &str, max_len: usize) -> Option<String> {
    if s.is_empty() {
        return None;
    }
    if s.len() <= max_len {
        Some(s.to_string())
    } else {
        Some(format!("{}...", &s[..max_len]))
    }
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
    fn test_session_configured_mapping() {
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
        let envelope = map_event_msg(&msg, "test-session", &mut seq);

        assert!(envelope.is_some());
        let env = envelope.unwrap();
        assert_eq!(env.seq, 1);
        assert_eq!(env.session_id, "test-session");

        if let Event::SessionStarted { workspace } = env.payload {
            assert_eq!(workspace, "/home/user/project");
        } else {
            panic!("Expected SessionStarted event");
        }
    }

    #[test]
    fn test_agent_message_delta_mapping() {
        let msg = EventMsg::AgentMessageDelta(AgentMessageDeltaEvent {
            delta: "Hello, world!".to_string(),
        });

        let mut seq = 0;
        let envelope = map_event_msg(&msg, "test-session", &mut seq);

        assert!(envelope.is_some());
        if let Event::ResponseChunk { content } = envelope.unwrap().payload {
            assert_eq!(content, "Hello, world!");
        } else {
            panic!("Expected ResponseChunk event");
        }
    }

    #[test]
    fn test_truncate_output() {
        assert_eq!(truncate_output("", 100), None);
        assert_eq!(truncate_output("short", 100), Some("short".to_string()));
        assert_eq!(
            truncate_output("this is a longer string", 10),
            Some("this is a ...".to_string())
        );
    }
}
