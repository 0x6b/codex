# Codex Serve Mode

Serve mode allows you to access and control a running Codex session remotely from your phone, tablet, or another computer. This enables "couch mode" - monitoring and interacting with Codex while away from your development machine.

## Overview

When you start serve mode, Codex:

1. Starts a web server that streams real-time events from your Codex session
2. Provides a web interface for monitoring agent activity and sending commands
3. Allows remote approval of tool calls (file edits, command executions)
4. Optionally creates a secure WireGuard tunnel for remote access

Serve mode operates in two configurations:

- **Local mode**: Web server bound to localhost for testing and local network access
- **Tunnel mode**: Secure WireGuard VPN tunnel for remote access from anywhere

## Starting Serve Mode

From the Codex TUI, use the `/serve` slash command:

```
/serve
```

This will display a picker with two options:

- **Local (localhost:8080)**: Starts the web server on your local machine only
- **Tunnel (WireGuard)**: Creates a secure tunnel and displays a QR code for your phone

### Local Mode

Local mode binds the web server to `127.0.0.1:8080` by default. This is useful for:

- Testing serve mode functionality
- Accessing Codex from the same machine (e.g., browser on the same laptop)
- Accessing from devices on your local network (via your machine's IP)

**To access the web UI:**

1. Start serve mode with `/serve` and select "Local"
2. Open your web browser to `http://localhost:8080`
3. The web interface will display real-time events from your Codex session

### Tunnel Mode

Tunnel mode creates a WireGuard VPN tunnel for secure remote access. This is ideal for:

- Accessing Codex from your phone or tablet while away from your desk
- Monitoring long-running Codex tasks from another location
- Securely connecting to Codex over the internet

**Prerequisites:**

- WireGuard installed on your remote device (phone, tablet, etc.)
- `sudo` access on the machine running Codex (required for WireGuard interface setup)
- The `codex-tunnel` binary (built with `cargo build -p codex-tunnel`)

**Setup steps:**

1. Start serve mode with `/serve` and select "Tunnel (WireGuard)"
2. Codex will request sudo permission to set up the WireGuard interface
3. A QR code will be displayed in your terminal
4. On your phone/tablet:
   - Open the WireGuard app
   - Tap "+" to add a tunnel
   - Select "Create from QR code"
   - Scan the QR code displayed by Codex
5. Enable the WireGuard connection
6. Open your mobile browser to the URL shown in the terminal (e.g., `http://10.13.13.1:8080`)

**How it works:**

- Codex spawns a `codex-tunnel` helper process that manages the WireGuard interface
- The tunnel creates a point-to-point encrypted connection between your device and Codex
- The web server binds to the WireGuard interface IP (e.g., `10.13.13.1`)
- All traffic is encrypted and authenticated by WireGuard

## Stopping Serve Mode

To stop the web server and close the tunnel:

```
/serve-stop
```

This will:

- Gracefully shut down the web server
- Terminate the WireGuard tunnel (if running)
- Clean up all associated resources

If no server is running, you'll see: `"No web server is running."`

## Web Interface Features

The web UI provides:

- **Real-time event stream**: See agent thinking, responses, and tool calls as they happen
- **Command execution monitoring**: View bash commands being executed and their output
- **File operation tracking**: See which files are being read, written, or edited
- **Approval interface**: Approve or reject tool calls remotely
- **MCP elicitation**: Accept, decline, or cancel MCP server requests
- **User input**: Send new prompts to Codex from your phone

## Security Model

Serve mode is designed with security in mind:

### Bind Address Validation

The web server enforces strict bind address rules:

- **0.0.0.0 is prohibited**: Binding to all interfaces is not allowed to prevent unintended exposure
- **Localhost requires explicit flag**: Binding to `127.0.0.1` requires the `allow_localhost` configuration flag
- **Private IPs allowed**: WireGuard IPs (10.x.x.x range) and other private IPs are permitted
- **Public IPs warned**: Binding to public IPs is allowed but logs a warning

### WireGuard Encryption

Tunnel mode uses WireGuard for transport security:

- **Encrypted**: All traffic is encrypted with modern cryptography (ChaCha20-Poly1305)
- **Authenticated**: Only your device with the correct keys can connect
- **Point-to-point**: Creates a direct, isolated connection between your device and Codex
- **Minimal attack surface**: WireGuard is a small, audited codebase (~4,000 lines)

### Data Redaction

Sensitive data is redacted before being sent to web clients:

- **File contents**: Only file paths are transmitted, not file contents
- **Long command outputs**: Command output is truncated to prevent excessive data transfer
- **Secrets**: Environment variables and credential data are not exposed

The `RedactedParams` type ensures that tool call parameters sent to the web interface contain only safe-to-display information:

```rust
pub struct RedactedParams {
    pub summary: String,           // Human-readable summary
    pub command_preview: Option<Vec<String>>,  // First few command tokens only
    pub file_path: Option<String>,  // File path (no contents)
}
```

### Approval Flow

Tool calls requiring approval follow this flow:

1. Agent proposes a tool call (e.g., running a bash command)
2. `ToolCallProposed` event is broadcast to all connected web clients with redacted parameters
3. User reviews the request in the web UI or TUI
4. User approves or rejects via web interface or TUI
5. `ToolCallApproved` or `ToolCallRejected` event is broadcast
6. Codex executes or skips the tool call based on the decision

This ensures that sensitive operations always require explicit user consent, even when accessing Codex remotely.

## Technical Architecture

Serve mode is built on several Rust crates:

- **codex-protocol**: Event types (`Event`, `EventEnvelope`, `ClientMessage`) shared across all components
- **codex-web**: HTTP/WebSocket server (Axum), static file serving, event broadcasting
- **codex-serve**: High-level orchestration (`ServeSession`) that manages web server lifecycle
- **codex-tunnel**: WireGuard tunnel management (spawned via sudo)
- **codex-tui**: TUI integration (`/serve` and `/serve-stop` commands)

The event flow is:

```
Codex Core → EventMsg → ServeSession → EventEnvelope → WebSocket → Web Client
           ↑                                                    ↓
           └─────────────── ClientMessage (Op) ←───────────────┘
```

## Troubleshooting

### "Could not find codex-tunnel binary"

Build the tunnel helper:

```bash
cargo build -p codex-tunnel --release
```

Ensure the binary is in your PATH or in the same directory as the `codex` executable.

### "Failed to start web server: binding to loopback is not allowed"

You need to use the `allow_localhost` flag for local mode. The TUI's "Local" option sets this automatically.

### WireGuard tunnel fails to start

- Ensure you have sudo access
- Check that WireGuard kernel module or userspace tools are installed
- Verify no other process is using the WireGuard listen port (default: 51820)

### Cannot connect from phone

- Verify the WireGuard connection is enabled in the WireGuard app
- Check that the endpoint URL matches what Codex displayed
- Ensure your firewall allows UDP traffic on the WireGuard port

## Limitations

- **Single session**: Only one serve session can run at a time per Codex instance
- **No authentication**: The web interface does not require a password (security relies on WireGuard tunnel)
- **TUI-only**: Serve mode is only available from the interactive TUI, not from `codex exec`

## Future Enhancements

Potential future additions:

- Multi-client synchronization (multiple users watching the same session)
- Session history and replay
- Mobile-optimized UI improvements
- Authentication layer for non-tunneled access
