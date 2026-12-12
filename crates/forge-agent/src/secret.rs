use std::fmt;

/// Secret credential wrapper that never prints its inner value via Debug or Display.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretString(String);

impl SecretString {
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl fmt::Display for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

pub fn redact_secrets(input: &str, secrets: &[&SecretString]) -> String {
    let mut out = input.to_string();
    for s in secrets {
        let raw = s.expose();
        if !raw.is_empty() {
            out = out.replace(raw, "[REDACTED]");
        }
    }
    out
}
