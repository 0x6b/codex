//! QR code rendering for ratatui
//!
//! Renders QR code to ratatui Lines using Unicode block characters.

use qrcode::QrCode;
use ratatui::text::Line;

/// QR code rendering errors
#[derive(Debug)]
pub enum QrError {
    EncodeFailed(String),
}

impl std::fmt::Display for QrError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            QrError::EncodeFailed(msg) => write!(f, "failed to encode QR code: {msg}"),
        }
    }
}

impl std::error::Error for QrError {}

/// Render QR code data to a vector of ratatui Lines
///
/// Uses Unicode half-block characters for compact display.
/// Two QR rows are combined into one terminal row.
///
/// Returns lines suitable for rendering in a ratatui widget.
pub fn render_qr_lines(data: &str) -> Result<Vec<Line<'static>>, QrError> {
    let code = QrCode::new(data.as_bytes()).map_err(|e| QrError::EncodeFailed(e.to_string()))?;

    let colors = code.to_colors();
    let width = code.width();

    let mut lines = Vec::new();

    // Add quiet zone (white border)
    let quiet_zone = 2;
    let full_width = width + quiet_zone * 2;

    // Top quiet zone (single row)
    let top_line = format!(" {}", "\u{2588}".repeat(full_width));
    lines.push(Line::from(top_line));

    // QR code rows (2 rows at a time using half blocks)
    // Unicode: █ = full block, ▀ = upper half, ▄ = lower half, (space) = empty
    for y in (0..width).step_by(2) {
        let mut row = String::from(" "); // Left margin

        // Left quiet zone
        for _ in 0..quiet_zone {
            row.push('\u{2588}');
        }

        for x in 0..width {
            let top = colors[y * width + x];
            let bottom = if y + 1 < width {
                colors[(y + 1) * width + x]
            } else {
                qrcode::Color::Light // Assume light if out of bounds
            };

            // Dark = black (the QR code modules)
            // Light = white (the background)
            // We use inverted colors for better terminal visibility
            let ch = match (top, bottom) {
                (qrcode::Color::Dark, qrcode::Color::Dark) => ' ',      // Both dark -> space
                (qrcode::Color::Light, qrcode::Color::Light) => '\u{2588}', // Both light -> full block
                (qrcode::Color::Dark, qrcode::Color::Light) => '\u{2584}', // Top dark, bottom light -> lower half
                (qrcode::Color::Light, qrcode::Color::Dark) => '\u{2580}', // Top light, bottom dark -> upper half
            };
            row.push(ch);
        }

        // Right quiet zone
        for _ in 0..quiet_zone {
            row.push('\u{2588}');
        }

        lines.push(Line::from(row));
    }

    // Bottom quiet zone
    let bottom_line = format!(" {}", "\u{2588}".repeat(full_width));
    lines.push(Line::from(bottom_line));

    Ok(lines)
}

/// Calculate the width (in characters) of a rendered QR code
pub fn qr_width(data: &str) -> Result<usize, QrError> {
    let code = QrCode::new(data.as_bytes()).map_err(|e| QrError::EncodeFailed(e.to_string()))?;
    let width = code.width();
    let quiet_zone = 2;
    // +1 for left margin
    Ok(1 + width + quiet_zone * 2)
}

/// Calculate the height (in lines) of a rendered QR code
pub fn qr_height(data: &str) -> Result<usize, QrError> {
    let code = QrCode::new(data.as_bytes()).map_err(|e| QrError::EncodeFailed(e.to_string()))?;
    let width = code.width();
    // Top quiet zone (1) + QR rows (width/2 rounded up) + bottom quiet zone (1)
    Ok(1 + (width + 1) / 2 + 1)
}
