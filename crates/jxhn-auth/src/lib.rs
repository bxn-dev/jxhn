//! Secret storage and redaction helpers.

use std::fmt;
use thiserror::Error;

#[derive(Clone)]
pub struct Secret(String);
impl Secret {
    #[must_use]
    pub fn new(value: String) -> Self {
        Self(value)
    }
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([REDACTED])")
    }
}
impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("secure credential store unavailable: {0}")]
    Store(String),
}

pub struct SecretStore;
impl SecretStore {
    pub fn set(name: &str, secret: &Secret) -> Result<(), AuthError> {
        keyring::Entry::new("jxhn", name)
            .and_then(|entry| entry.set_password(secret.expose()))
            .map_err(|error| AuthError::Store(error.to_string()))
    }
    pub fn get(name: &str) -> Result<Secret, AuthError> {
        keyring::Entry::new("jxhn", name)
            .and_then(|entry| entry.get_password())
            .map(Secret)
            .map_err(|error| AuthError::Store(error.to_string()))
    }
    pub fn delete(name: &str) -> Result<(), AuthError> {
        keyring::Entry::new("jxhn", name)
            .and_then(|entry| entry.delete_credential())
            .map_err(|error| AuthError::Store(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn secret_is_redacted() {
        let secret = Secret::new("token-123".into());
        assert!(!format!("{secret:?} {secret}").contains("token-123"));
    }
}
