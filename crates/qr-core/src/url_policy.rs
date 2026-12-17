//! Strict payload and WHATWG URL validation (`UrlPolicy`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::CoreError;

/// Policy controlling which payload schemes are accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PayloadPolicy {
    /// Only `https://` URLs are accepted (default).
    #[default]
    HttpsOnly,
    /// Allows `https://`, `mailto:`, and `tel:` URIs.
    HttpsMailtoTel,
    /// Allows arbitrary non-empty UTF-8 plain text (still blocks control chars and dangerous URI schemes).
    PlainText,
}

/// Validated `https://` URL guaranteed safe for SVG 2 `<a href="...">` embedding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedHttpsUrl(String);

impl ValidatedHttpsUrl {
    /// Returns the validated URL string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Validated QR payload ready for ISO/IEC 18004 encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedPayload {
    raw: String,
    hyperlink: Option<ValidatedHttpsUrl>,
}

impl ValidatedPayload {
    /// Validates `input` according to `policy`.
    pub fn parse(input: &str, policy: PayloadPolicy) -> Result<Self, CoreError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(CoreError::InvalidUrl {
                reason: "payload must not be empty".to_owned(),
            });
        }
        if trimmed.chars().any(char::is_control) {
            return Err(CoreError::InvalidUrl {
                reason: "payload contains forbidden control characters".to_owned(),
            });
        }

        let lower = trimmed.to_ascii_lowercase();
        for forbidden in ["javascript:", "data:", "file:", "vbscript:", "blob:"] {
            if lower.starts_with(forbidden) {
                return Err(CoreError::InvalidUrl {
                    reason: format!("forbidden URI scheme `{forbidden}`"),
                });
            }
        }

        match policy {
            PayloadPolicy::HttpsOnly => {
                let parsed = Url::parse(trimmed).map_err(|e| CoreError::InvalidUrl {
                    reason: format!("malformed URL: {e}"),
                })?;
                if parsed.scheme() != "https" || parsed.host_str().is_none() {
                    return Err(CoreError::InvalidUrl {
                        reason: format!(
                            "only `https://` URLs with a valid host are allowed (got scheme `{}`)",
                            parsed.scheme()
                        ),
                    });
                }
                let canonical = trimmed.to_owned();
                Ok(Self {
                    hyperlink: Some(ValidatedHttpsUrl(canonical.clone())),
                    raw: canonical,
                })
            }
            PayloadPolicy::HttpsMailtoTel => {
                let parsed = Url::parse(trimmed).map_err(|e| CoreError::InvalidUrl {
                    reason: format!("malformed URI: {e}"),
                })?;
                match parsed.scheme() {
                    "https" if parsed.host_str().is_some() => Ok(Self {
                        hyperlink: Some(ValidatedHttpsUrl(trimmed.to_owned())),
                        raw: trimmed.to_owned(),
                    }),
                    "mailto" | "tel" => Ok(Self {
                        hyperlink: None,
                        raw: trimmed.to_owned(),
                    }),
                    other => Err(CoreError::InvalidUrl {
                        reason: format!(
                            "scheme `{other}` is not allowed under HttpsMailtoTel policy"
                        ),
                    }),
                }
            }
            PayloadPolicy::PlainText => {
                let hyperlink = Url::parse(trimmed)
                    .ok()
                    .filter(|u| u.scheme() == "https" && u.host_str().is_some())
                    .map(|_| ValidatedHttpsUrl(trimmed.to_owned()));
                Ok(Self {
                    raw: trimmed.to_owned(),
                    hyperlink,
                })
            }
        }
    }

    /// Returns the exact payload string to encode into the QR matrix.
    pub fn as_str(&self) -> &str {
        &self.raw
    }

    /// Returns a `ValidatedHttpsUrl` if this payload is eligible for SVG `<a href>` embedding.
    pub fn hyperlink(&self) -> Option<&ValidatedHttpsUrl> {
        self.hyperlink.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_https_and_preserves_exact_payload() {
        let p = ValidatedPayload::parse(
            "https://example.com/promo?a=1&b=2",
            PayloadPolicy::HttpsOnly,
        )
        .unwrap();
        assert_eq!(p.as_str(), "https://example.com/promo?a=1&b=2");
        assert!(p.hyperlink().is_some());
    }

    #[test]
    fn rejects_dangerous_schemes_and_control_chars() {
        for bad in [
            "javascript:alert(1)",
            "JAVASCRIPT:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "file:///etc/passwd",
            "http://insecure.example.com",
            "https://example.com/\nnewline",
            "https://example.com/\0null",
            "",
        ] {
            assert!(
                ValidatedPayload::parse(bad, PayloadPolicy::HttpsOnly).is_err(),
                "expected rejection for `{bad}`"
            );
        }
    }

    #[test]
    fn supports_opt_in_mailto_tel_and_plaintext() {
        let mail = ValidatedPayload::parse("mailto:hi@example.com", PayloadPolicy::HttpsMailtoTel)
            .unwrap();
        assert!(mail.hyperlink().is_none());

        let txt = ValidatedPayload::parse("WIFI:T:WPA;S:Corp;P:secret;;", PayloadPolicy::PlainText)
            .unwrap();
        assert_eq!(txt.as_str(), "WIFI:T:WPA;S:Corp;P:secret;;");
        assert!(ValidatedPayload::parse("javascript:void(0)", PayloadPolicy::PlainText).is_err());
    }
}
