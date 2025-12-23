use codex_protocol::client_message::ClientMessage;

#[test]
fn test_approve_with_policy_serialization() {
    let msg = ClientMessage::ApproveWithPolicy {
        tool_call_id: "call123".to_string(),
        proposed_amendment: "npm install".to_string(),
    };

    let json = serde_json::to_string(&msg).unwrap();
    eprintln!("ApproveWithPolicy JSON: {}", json);
    assert!(json.contains("\"type\":\"approve_with_policy\""));
    assert!(json.contains("\"tool_call_id\":\"call123\""));
    assert!(json.contains("\"proposed_amendment\":\"npm install\""));
}

#[test]
fn test_abort_serialization() {
    let msg = ClientMessage::Abort {
        tool_call_id: "call456".to_string(),
        reason: Some("Not safe".to_string()),
    };

    let json = serde_json::to_string(&msg).unwrap();
    eprintln!("Abort (with reason) JSON: {}", json);
    assert!(json.contains("\"type\":\"abort\""));
    assert!(json.contains("\"tool_call_id\":\"call456\""));
    assert!(json.contains("\"reason\":\"Not safe\""));
}

#[test]
fn test_abort_without_reason() {
    let msg = ClientMessage::Abort {
        tool_call_id: "call789".to_string(),
        reason: None,
    };

    let json = serde_json::to_string(&msg).unwrap();
    eprintln!("Abort (no reason) JSON: {}", json);
    assert!(json.contains("\"type\":\"abort\""));
    assert!(json.contains("\"tool_call_id\":\"call789\""));
}
