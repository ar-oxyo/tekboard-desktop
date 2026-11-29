//! QR code of a pairing link, as one SVG path (the window draws it; no image, no script).

use serde::Serialize;

use crate::error::{AppError, Result};

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Qr {
    /// Side of the square, quiet zone included, in modules.
    pub size: i32,
    /// `M x y h1v1h-1z` for each dark module.
    pub path: String,
}

const QUIET: i32 = 4;

pub fn encode(text: &str) -> Result<Qr> {
    let qr = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium)
        .map_err(|_| AppError::new("qr_failed", "QR code impossible pour ce lien."))?;
    let n = qr.size();
    let mut path = String::with_capacity((n * n * 6) as usize);
    for y in 0..n {
        for x in 0..n {
            if qr.get_module(x, y) {
                path.push_str(&format!("M{} {}h1v1h-1z", x + QUIET, y + QUIET));
            }
        }
    }
    Ok(Qr { size: n + 2 * QUIET, path })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_pairing_link_fits_and_draws() {
        let link = format!("https://cloud.example.org/m/pair#{}.{}.{}", "a".repeat(32), "B".repeat(87), "c".repeat(43));
        let q = super::encode(&link).unwrap();
        assert!(q.size > 21 && q.path.starts_with('M') && q.path.ends_with('z'));
        assert!(q.path.chars().all(|c| c.is_ascii_digit() || " Mhvz-1".contains(c)));
    }
}
