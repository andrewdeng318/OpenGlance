use crate::state::CredentialStatus;
use keyring::Entry;
use url::Url;

const SERVICE_NAME: &str = "org.openglance.desktop";

pub fn normalize_origin(raw_url: &str) -> Result<String, String> {
    let parsed = Url::parse(raw_url.trim()).map_err(|err| format!("Invalid URL: {err}"))?;
    let scheme = parsed.scheme();
    if scheme != "https" && scheme != "http" {
        return Err("Endpoint URL must use https:// or http://".into());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "Endpoint URL is missing a host".to_string())?;
    let port = parsed.port_or_known_default().unwrap_or(0);
    let is_default_port = (scheme == "https" && port == 443) || (scheme == "http" && port == 80);
    if is_default_port {
        Ok(format!("{scheme}://{host}"))
    } else {
        Ok(format!("{scheme}://{host}:{port}"))
    }
}

fn account_key(provider: &str, origin: &str) -> String {
    format!("{provider}::{origin}")
}

fn entry_for(provider: &str, origin: &str) -> Result<Entry, String> {
    Entry::new(SERVICE_NAME, &account_key(provider, origin))
        .map_err(|err| format!("Credential store entry error: {err}"))
}

pub fn save_api_key(provider: &str, raw_url: &str, secret: &str) -> CredentialStatus {
    let origin = match normalize_origin(raw_url) {
        Ok(o) => o,
        Err(err) => {
            return CredentialStatus {
                provider: provider.into(),
                origin: String::new(),
                configured: false,
                error: Some(err),
            };
        }
    };
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return delete_api_key(provider, &origin);
    }
    match entry_for(provider, &origin).and_then(|entry| {
        entry
            .set_password(trimmed)
            .map_err(|err| format!("Credential store write failed: {err}"))
    }) {
        Ok(()) => CredentialStatus {
            provider: provider.into(),
            origin,
            configured: true,
            error: None,
        },
        Err(err) => CredentialStatus {
            provider: provider.into(),
            origin,
            configured: false,
            error: Some(err),
        },
    }
}

pub fn delete_api_key(provider: &str, raw_url: &str) -> CredentialStatus {
    let origin = match normalize_origin(raw_url) {
        Ok(o) => o,
        Err(_) => raw_url.trim().into(),
    };
    let result = entry_for(provider, &origin).and_then(|entry| match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(format!("Credential store delete failed: {err}")),
    });
    CredentialStatus {
        provider: provider.into(),
        origin,
        configured: false,
        error: result.err(),
    }
}

pub fn credential_status(provider: &str, raw_url: &str) -> CredentialStatus {
    let origin = match normalize_origin(raw_url) {
        Ok(o) => o,
        Err(_) => {
            return CredentialStatus {
                provider: provider.into(),
                origin: String::new(),
                configured: false,
                error: None,
            };
        }
    };
    match entry_for(provider, &origin).and_then(|entry| match entry.get_password() {
        Ok(val) => Ok(!val.is_empty()),
        Err(keyring::Error::NoEntry) => Ok(false),
        Err(err) => Err(format!("Credential store access error: {err}")),
    }) {
        Ok(configured) => CredentialStatus {
            provider: provider.into(),
            origin,
            configured,
            error: None,
        },
        Err(err) => CredentialStatus {
            provider: provider.into(),
            origin,
            configured: false,
            error: Some(err),
        },
    }
}

/// Internal Rust-only secret fetch. Never expose this value over Tauri IPC.
pub fn load_api_key_internal(provider: &str, raw_url: &str) -> Result<Option<String>, String> {
    let origin = normalize_origin(raw_url)?;
    let entry = entry_for(provider, &origin)?;
    match entry.get_password() {
        Ok(val) if !val.is_empty() => Ok(Some(val)),
        Ok(_) | Err(keyring::Error::NoEntry) => Ok(None),
        Err(err) => Err(format!("Credential store read failed: {err}")),
    }
}
