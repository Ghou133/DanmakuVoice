//! Bounded, local-only QR rasterization for native login presentation.
//! The original scan payload is never retained or exposed by this value.
use qrcode::{Color, EcLevel, QrCode, Version, types::QrError};
use std::fmt;
use zeroize::Zeroizing;

const QUIET_ZONE: usize = 4;
const MAX_MODULES: usize = 177;
const MAX_PAYLOAD_BYTES: usize = 2953;
const MAX_SIDE: usize = MAX_MODULES + 2 * QUIET_ZONE;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NativeQrPixelError {
    InvalidPayload,
    PayloadTooLong,
    Unencodable,
}

impl fmt::Display for NativeQrPixelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidPayload => "invalid QR payload",
            Self::PayloadTooLong => "QR payload exceeds the size limit",
            Self::Unencodable => "cannot encode the QR payload",
        })
    }
}

impl std::error::Error for NativeQrPixelError {}

/// Owned, render-only row-major Gray8 QR raster. Anyone who sees the pixels
/// can recover the scan payload; do not serialize, log, capture or copy to
/// the clipboard. Final drop wipes the owned CPU buffer on a best-effort
/// basis. It cannot erase encoder intermediates or external/GPU copies:
/// consumers must dispose of their render resources as soon as they retire.
pub struct NativeQrPixels {
    side: usize,
    pixels: Zeroizing<Vec<u8>>,
}

impl NativeQrPixels {
    /// Blank render-only placeholder for the isolated login simulator.
    /// Does not encode a URL or a QR symbol and must never be scannable.
    #[cfg(feature = "qa-native-login")]
    pub(crate) fn synthetic_placeholder() -> Self {
        const SIDE: usize = 29;
        Self {
            side: SIDE,
            pixels: Zeroizing::new(vec![u8::MAX; SIDE * SIDE]),
        }
    }

    /// Render the already-provided scan payload verbatim. This function
    /// neither fetches nor navigates a URL, and has no provider knowledge.
    pub(crate) fn from_url(url: &str) -> Result<Self, NativeQrPixelError> {
        if url.len() > MAX_PAYLOAD_BYTES {
            return Err(NativeQrPixelError::PayloadTooLong);
        }
        if url.is_empty() || url.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
            return Err(NativeQrPixelError::InvalidPayload);
        }

        // Preserve the prior medium error correction for ordinary QR URLs.
        // At the longest Model 2 byte payloads, normal version 40-L is
        // necessary; it remains within the same arithmetic/allocation bounds.
        let code = match QrCode::new(url.as_bytes()) {
            Err(QrError::DataTooLong) => {
                QrCode::with_error_correction_level(url.as_bytes(), EcLevel::L)
            }
            result => result,
        }
        .map_err(|_| NativeQrPixelError::Unencodable)?;
        let width = code.width();
        if !matches!(code.version(), Version::Normal(1..=40)) || width > MAX_MODULES {
            return Err(NativeQrPixelError::Unencodable);
        }
        let side = width + 2 * QUIET_ZONE;
        debug_assert!(side <= MAX_SIDE);
        let mut pixels = Zeroizing::new(vec![255; side * side]);
        for y in 0..width {
            let start = (y + QUIET_ZONE) * side + QUIET_ZONE;
            for (x, value) in pixels[start..start + width].iter_mut().enumerate() {
                if code[(x, y)] == Color::Dark {
                    *value = 0;
                }
            }
        }
        Ok(Self { side, pixels })
    }

    /// Width and height in pixels, including four white modules on each edge.
    pub fn side(&self) -> usize {
        self.side
    }

    /// Borrow the square row-major raster: white = 255, black = 0.
    pub fn as_gray8(&self) -> &[u8] {
        self.pixels.as_slice()
    }
}

impl fmt::Debug for NativeQrPixels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeQrPixels")
            .field("side", &self.side)
            .field("pixels", &"<redacted>")
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = "https://example.invalid/scan?nonce=synthetic-qr-value";

    fn assert_raster_bounds(qr: &NativeQrPixels) {
        let side = qr.side();
        let bytes = qr.as_gray8();
        assert!((29..=MAX_SIDE).contains(&side));
        assert_eq!(bytes.len(), side * side);
        for (i, &v) in bytes.iter().enumerate() {
            let (x, y) = (i % side, i / side);
            assert!(v == 0 || v == 255);
            if x < QUIET_ZONE || x >= side - QUIET_ZONE || y < QUIET_ZONE || y >= side - QUIET_ZONE
            {
                assert_eq!(v, 255, "non-white border at ({x}, {y})");
            }
        }
        assert!(bytes.contains(&0));
    }

    #[test]
    fn uses_model_two_modules_and_four_white_modules_per_edge() {
        let qr = NativeQrPixels::from_url(FIXTURE).unwrap();
        let reference = QrCode::new(FIXTURE.as_bytes()).unwrap();
        assert_raster_bounds(&qr);
        assert_eq!(qr.side(), reference.width() + 2 * QUIET_ZONE);
        for y in 0..reference.width() {
            for x in 0..reference.width() {
                let luma = if reference[(x, y)] == Color::Dark {
                    0
                } else {
                    255
                };
                assert_eq!(
                    qr.as_gray8()[(y + QUIET_ZONE) * qr.side() + x + QUIET_ZONE],
                    luma
                );
            }
        }
    }

    #[test]
    fn byte_limit_and_largest_square_are_exact() {
        let prefix = "https://example.invalid/";
        let mut payload = format!("{prefix}{}", "a".repeat(MAX_PAYLOAD_BYTES - prefix.len()));
        assert_eq!(payload.len(), MAX_PAYLOAD_BYTES);
        let qr = NativeQrPixels::from_url(&payload).unwrap();
        assert_raster_bounds(&qr);
        assert_eq!(qr.side(), 185);
        assert_eq!(qr.as_gray8().len(), 34_225);
        payload.push('a');
        assert_eq!(
            NativeQrPixels::from_url(&payload).unwrap_err(),
            NativeQrPixelError::PayloadTooLong
        );
        let over_bytes = format!("{prefix}{}", "测".repeat(MAX_PAYLOAD_BYTES / 3));
        assert!(over_bytes.chars().count() < MAX_PAYLOAD_BYTES);
        assert_eq!(
            NativeQrPixels::from_url(&over_bytes).unwrap_err(),
            NativeQrPixelError::PayloadTooLong
        );
    }

    #[cfg(feature = "qa-native-login")]
    #[test]
    fn synthetic_placeholder_is_exactly_blank_without_a_scan_pattern() {
        let raster = NativeQrPixels::synthetic_placeholder();
        assert_eq!(raster.side(), 29);
        assert_eq!(raster.as_gray8(), &[255; 29 * 29]);
    }

    #[test]
    fn invalid_input_and_debug_never_echo_payload_or_pixels() {
        let invalid = format!("{FIXTURE}\nrejected-fixture");
        let err = NativeQrPixels::from_url(&invalid).unwrap_err();
        assert_eq!(err, NativeQrPixelError::InvalidPayload);
        assert_eq!(err.to_string(), "invalid QR payload");
        assert_eq!(format!("{err:?}"), "InvalidPayload");
        assert_eq!(
            NativeQrPixels::from_url("").unwrap_err(),
            NativeQrPixelError::InvalidPayload
        );
        let qr = NativeQrPixels::from_url(FIXTURE).unwrap();
        assert_eq!(
            format!("{qr:?}"),
            format!(
                "NativeQrPixels {{ side: {}, pixels: \"<redacted>\" }}",
                qr.side()
            )
        );
    }
}
