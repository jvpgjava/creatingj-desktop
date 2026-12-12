use crate::AiClientError;
use crate::models::{PasswordLoginResponse, TokenPairResponse};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

const SERVICE_NAME: &str = "creatingj-studio";
const ENTRY_USER: &str = "oauth-session";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredSession {
    pub access_token: String,
    pub refresh_token: String,
    pub access_token_expires_at: String,
    pub refresh_token_expires_at: String,
    pub user_id: String,
    pub email: String,
    #[serde(default)]
    pub roles: Vec<String>,
}

impl StoredSession {
    pub fn from_token_pair(pair: TokenPairResponse) -> Self {
        Self {
            access_token: pair.access_token,
            refresh_token: pair.refresh_token,
            access_token_expires_at: pair.access_token_expires_at,
            refresh_token_expires_at: pair.refresh_token_expires_at,
            user_id: pair.user_id,
            email: pair.email,
            roles: pair.roles,
        }
    }

    pub fn from_password_login(resp: PasswordLoginResponse) -> Self {
        Self {
            access_token: resp.access_token,
            refresh_token: String::new(),
            access_token_expires_at: resp.expires_at,
            refresh_token_expires_at: String::new(),
            user_id: resp.user_id,
            email: resp.email,
            roles: resp.roles,
        }
    }
}

pub trait CredentialStore: Send + Sync {
    fn load(&self) -> Result<Option<StoredSession>, AiClientError>;
    fn save(&self, session: &StoredSession) -> Result<(), AiClientError>;
    fn clear(&self) -> Result<(), AiClientError>;
}

pub struct OsKeyringStore;

impl CredentialStore for OsKeyringStore {
    fn load(&self) -> Result<Option<StoredSession>, AiClientError> {
        let entry = keyring::Entry::new(SERVICE_NAME, ENTRY_USER)
            .map_err(|e| AiClientError::Storage(e.to_string()))?;
        match entry.get_password() {
            Ok(raw) => {
                if raw.trim().is_empty() {
                    Ok(None)
                } else {
                    serde_json::from_str(&raw)
                        .map(Some)
                        .map_err(|e| AiClientError::Storage(e.to_string()))
                }
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(AiClientError::Storage(err.to_string())),
        }
    }

    fn save(&self, session: &StoredSession) -> Result<(), AiClientError> {
        let entry = keyring::Entry::new(SERVICE_NAME, ENTRY_USER)
            .map_err(|e| AiClientError::Storage(e.to_string()))?;
        let raw =
            serde_json::to_string(session).map_err(|e| AiClientError::Storage(e.to_string()))?;
        entry
            .set_password(&raw)
            .map_err(|e| AiClientError::Storage(e.to_string()))
    }

    fn clear(&self) -> Result<(), AiClientError> {
        let entry = keyring::Entry::new(SERVICE_NAME, ENTRY_USER)
            .map_err(|e| AiClientError::Storage(e.to_string()))?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(AiClientError::Storage(err.to_string())),
        }
    }
}

#[derive(Default)]
pub struct InMemoryCredentialStore {
    inner: Mutex<Option<StoredSession>>,
}

impl CredentialStore for InMemoryCredentialStore {
    fn load(&self) -> Result<Option<StoredSession>, AiClientError> {
        self.inner
            .lock()
            .map(|g| g.clone())
            .map_err(|_| AiClientError::Storage("lock poisoned".to_owned()))
    }

    fn save(&self, session: &StoredSession) -> Result<(), AiClientError> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| AiClientError::Storage("lock poisoned".to_owned()))?;
        *guard = Some(session.clone());
        Ok(())
    }

    fn clear(&self) -> Result<(), AiClientError> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| AiClientError::Storage("lock poisoned".to_owned()))?;
        *guard = None;
        Ok(())
    }
}
