//! Popup view for displaying WireGuard tunnel configuration.
//!
//! Shows a QR code on the left and configuration text on the right,
//! dismissible with ESC or Enter.

use crossterm::event::KeyCode;
use crossterm::event::KeyEvent;
use crossterm::event::KeyModifiers;
use ratatui::buffer::Buffer;
use ratatui::layout::Constraint;
use ratatui::layout::Layout;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::text::Span;
use ratatui::widgets::Block;
use ratatui::widgets::Borders;
use ratatui::widgets::Clear;
use ratatui::widgets::Paragraph;
use ratatui::widgets::Widget;
use ratatui::widgets::Wrap;

use crate::qr_render::qr_height;
use crate::qr_render::qr_width;
use crate::qr_render::render_qr_lines;
use crate::render::renderable::Renderable;

use super::CancellationEvent;
use super::bottom_pane_view::BottomPaneView;

/// Popup view displaying WireGuard configuration with QR codes.
pub(crate) struct TunnelConfigView {
    /// The WireGuard client configuration text.
    client_config: String,
    /// Web UI URL to display.
    web_url: String,
    /// Pre-rendered WireGuard config QR code lines.
    wg_qr_lines: Vec<Line<'static>>,
    /// WireGuard QR code width in characters.
    wg_qr_width: usize,
    /// WireGuard QR code height in lines.
    wg_qr_height: usize,
    /// Pre-rendered web URL QR code lines.
    url_qr_lines: Vec<Line<'static>>,
    /// Web URL QR code width in characters.
    url_qr_width: usize,
    /// Web URL QR code height in lines.
    url_qr_height: usize,
    /// Whether the view should be dismissed.
    complete: bool,
}

impl TunnelConfigView {
    /// Create a new TunnelConfigView.
    ///
    /// `client_config` is the WireGuard configuration text to display.
    /// `web_url` is the URL for the web UI.
    pub(crate) fn new(client_config: String, web_url: String) -> Self {
        // Pre-render the WireGuard config QR code
        let (wg_qr_lines, wg_qr_width, wg_qr_height) = match render_qr_lines(&client_config) {
            Ok(lines) => {
                let width = qr_width(&client_config).unwrap_or(0);
                let height = qr_height(&client_config).unwrap_or(0);
                (lines, width, height)
            }
            Err(_) => (vec![Line::from("(QR generation failed)".dim())], 25, 1),
        };

        // Pre-render the web URL QR code
        let (url_qr_lines, url_qr_width, url_qr_height) = match render_qr_lines(&web_url) {
            Ok(lines) => {
                let width = qr_width(&web_url).unwrap_or(0);
                let height = qr_height(&web_url).unwrap_or(0);
                (lines, width, height)
            }
            Err(_) => (vec![Line::from("(QR generation failed)".dim())], 25, 1),
        };

        Self {
            client_config,
            web_url,
            wg_qr_lines,
            wg_qr_width,
            wg_qr_height,
            url_qr_lines,
            url_qr_width,
            url_qr_height,
            complete: false,
        }
    }
}

impl BottomPaneView for TunnelConfigView {
    fn handle_key_event(&mut self, key_event: KeyEvent) {
        match key_event {
            KeyEvent {
                code: KeyCode::Esc, ..
            }
            | KeyEvent {
                code: KeyCode::Enter,
                modifiers: KeyModifiers::NONE,
                ..
            } => {
                self.complete = true;
            }
            _ => {}
        }
    }

    fn on_ctrl_c(&mut self) -> CancellationEvent {
        self.complete = true;
        CancellationEvent::Handled
    }

    fn is_complete(&self) -> bool {
        self.complete
    }
}

impl Renderable for TunnelConfigView {
    fn desired_height(&self, _width: u16) -> u16 {
        // Height needed for larger QR code + 2 lines for label
        let qr_height = self.wg_qr_height.max(self.url_qr_height) + 2;
        let config_lines = self.client_config.lines().count();
        let content_height = qr_height.max(config_lines) as u16;
        // Box border (2) + content + 2 padding lines + hint
        2 + content_height + 2 + 1
    }

    fn cursor_pos(&self, _area: Rect) -> Option<(u16, u16)> {
        None // No cursor in this view
    }

    fn render(&self, area: Rect, buf: &mut Buffer) {
        if area.height < 5 || area.width < 20 {
            return;
        }

        // Clear the area first
        Clear.render(area, buf);

        // Create the outer block with title
        let block = Block::default().borders(Borders::ALL).title(" Serve Mode ");

        let inner = block.inner(area);
        block.render(area, buf);

        if inner.height < 3 || inner.width < 10 {
            return;
        }

        // Reserve bottom line for hint
        let content_area = Rect {
            x: inner.x,
            y: inner.y,
            width: inner.width,
            height: inner.height.saturating_sub(2),
        };

        let hint_area = Rect {
            x: inner.x,
            y: inner.y + inner.height.saturating_sub(1),
            width: inner.width,
            height: 1,
        };

        // Split content area into three columns: WG QR | URL QR | Config
        let wg_qr_width = (self.wg_qr_width as u16).saturating_add(2);
        let url_qr_width = (self.url_qr_width as u16).saturating_add(2);

        let [wg_area, url_area, config_area] = Layout::horizontal([
            Constraint::Length(wg_qr_width.max(25)),
            Constraint::Length(url_qr_width.max(20)),
            Constraint::Min(20),
        ])
        .areas(content_area);

        // Render WireGuard QR code
        self.render_wg_qr_section(wg_area, buf);

        // Render Web URL QR code
        self.render_url_qr_section(url_area, buf);

        // Render config text on the right
        self.render_config_section(config_area, buf);

        // Render hint line at bottom
        let hint_line = Line::from(vec![
            "  Press ".dim(),
            Span::from("ESC").bold(),
            " or ".dim(),
            Span::from("Enter").bold(),
            " to dismiss".dim(),
        ]);
        Paragraph::new(hint_line).render(hint_area, buf);
    }
}

impl TunnelConfigView {
    fn render_wg_qr_section(&self, area: Rect, buf: &mut Buffer) {
        if area.height < 2 || area.width < 5 {
            return;
        }

        let mut lines: Vec<Line<'static>> = Vec::new();

        // Add WireGuard QR code lines
        for line in &self.wg_qr_lines {
            lines.push(line.clone());
        }

        // Add label
        lines.push(Line::from(""));
        lines.push(Line::from("WireGuard Config".bold()));
        lines.push(Line::from("(scan with WireGuard app)".dim()));

        Paragraph::new(lines).render(area, buf);
    }

    fn render_url_qr_section(&self, area: Rect, buf: &mut Buffer) {
        if area.height < 2 || area.width < 5 {
            return;
        }

        let mut lines: Vec<Line<'static>> = Vec::new();

        // Add web URL QR code lines
        for line in &self.url_qr_lines {
            lines.push(line.clone());
        }

        // Add label
        lines.push(Line::from(""));
        lines.push(Line::from(self.web_url.clone().bold()));
        lines.push(Line::from("(scan to open in browser)".dim()));

        Paragraph::new(lines).render(area, buf);
    }

    fn render_config_section(&self, area: Rect, buf: &mut Buffer) {
        if area.height < 2 || area.width < 10 {
            return;
        }

        // Build lines from config text
        let lines: Vec<Line<'static>> = self
            .client_config
            .lines()
            .map(|line| {
                // Highlight section headers
                if line.starts_with('[') && line.ends_with(']') {
                    Line::from(line.to_string().bold())
                } else if let Some((key, value)) = line.split_once(" = ") {
                    Line::from(vec![
                        Span::from(key.to_string()).dim(),
                        Span::from(" = "),
                        Span::from(value.to_string()),
                    ])
                } else {
                    Line::from(line.to_string())
                }
            })
            .collect();

        let para = Paragraph::new(lines).wrap(Wrap { trim: false });
        para.render(area, buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render_view(view: &TunnelConfigView, width: u16, height: u16) -> String {
        let area = Rect::new(0, 0, width, height);
        let mut buf = Buffer::empty(area);
        view.render(area, &mut buf);

        let mut lines: Vec<String> = (0..area.height)
            .map(|row| {
                let mut line = String::new();
                for col in 0..area.width {
                    let symbol = buf[(area.x + col, area.y + row)].symbol();
                    if symbol.is_empty() {
                        line.push(' ');
                    } else {
                        line.push_str(symbol);
                    }
                }
                line.trim_end().to_string()
            })
            .collect();

        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        lines.join("\n")
    }

    #[test]
    fn tunnel_config_view_renders() {
        let config = "[Interface]\nPrivateKey = abc123\nAddress = 10.100.0.2/32\n\n[Peer]\nPublicKey = xyz789\nEndpoint = 192.168.1.10:51820\nAllowedIPs = 10.100.0.1/32";
        let view = TunnelConfigView::new(config.to_string(), "http://10.100.0.1:8080".to_string());

        // Use the view's desired height to ensure everything fits
        let width = 100;
        let height = view.desired_height(width);
        let rendered = render_view(&view, width, height);
        assert!(rendered.contains("Serve Mode"));
        assert!(rendered.contains("ESC"));
        assert!(rendered.contains("Enter"));
        assert!(
            rendered.contains("http://10.100.0.1:8080"),
            "Expected URL in rendered output:\n{rendered}"
        );
    }

    #[test]
    fn tunnel_config_view_dismisses_on_esc() {
        let view_config = "[Interface]\nAddress = 10.100.0.2/32";
        let mut view = TunnelConfigView::new(view_config.to_string(), "http://test".to_string());

        assert!(!view.is_complete());
        view.handle_key_event(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(view.is_complete());
    }

    #[test]
    fn tunnel_config_view_dismisses_on_enter() {
        let view_config = "[Interface]\nAddress = 10.100.0.2/32";
        let mut view = TunnelConfigView::new(view_config.to_string(), "http://test".to_string());

        assert!(!view.is_complete());
        view.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(view.is_complete());
    }
}
