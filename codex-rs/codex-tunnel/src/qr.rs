//! QR code generation for WireGuard client config
//!
//! Renders QR code to terminal using Unicode block characters.

use qrcode::QrCode;

/// Print QR code to stderr for the given data with custom header
///
/// Uses Unicode half-block characters for compact display.
/// Two QR rows are combined into one terminal row.
pub fn print_qr_code_with_header(data: &str, header: &str) -> Result<(), QrError> {
    let code = QrCode::new(data.as_bytes()).map_err(|e| QrError::EncodeFailed(e.to_string()))?;

    let colors = code.to_colors();
    let width = code.width();

    // Print to stderr (stdout is reserved for JSON)
    eprintln!();
    eprintln!("{}", header);
    eprintln!();

    render_qr(&colors, width);

    Ok(())
}

/// Print QR code to stderr for WireGuard config
///
/// Uses Unicode half-block characters for compact display.
/// Two QR rows are combined into one terminal row.
/// The QR code is scannable by the WireGuard iOS/Android app.
pub fn print_qr_code(data: &str) -> Result<(), QrError> {
    print_qr_code_with_header(data, "Scan this QR code with WireGuard app:")
}

/// Render QR code colors to stderr
fn render_qr(colors: &[qrcode::Color], width: usize) {
    // Add quiet zone (white border)
    let quiet_zone = 2;
    let full_width = width + quiet_zone * 2;

    // Print top quiet zone (single row, will pair with first QR row)
    eprint!(" "); // Left margin
    for _ in 0..full_width {
        eprint!("\u{2588}"); // Full block (white)
    }
    eprintln!();

    // Print QR code rows (2 rows at a time using half blocks)
    // Unicode: █ = full block, ▀ = upper half, ▄ = lower half, (space) = empty
    for y in (0..width).step_by(2) {
        eprint!(" "); // Left margin

        // Left quiet zone
        for _ in 0..quiet_zone {
            eprint!("\u{2588}");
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
                (qrcode::Color::Dark, qrcode::Color::Dark) => ' ', // Both dark -> space
                (qrcode::Color::Light, qrcode::Color::Light) => '\u{2588}', // Both light -> full block
                (qrcode::Color::Dark, qrcode::Color::Light) => '\u{2584}', // Top dark, bottom light -> lower half
                (qrcode::Color::Light, qrcode::Color::Dark) => '\u{2580}', // Top light, bottom dark -> upper half
            };
            eprint!("{}", ch);
        }

        // Right quiet zone
        for _ in 0..quiet_zone {
            eprint!("\u{2588}");
        }

        eprintln!();
    }

    // Print bottom quiet zone
    eprint!(" "); // Left margin
    for _ in 0..full_width {
        eprint!("\u{2588}");
    }
    eprintln!();

    eprintln!();
}

/// QR code errors
#[derive(Debug, thiserror::Error)]
pub enum QrError {
    #[error("failed to encode QR code: {0}")]
    EncodeFailed(String),
}
