//! What the Kotlin and Swift apps see of the mail engine.
//! Calls that use the network block, so the apps make them on a background thread.

use hauspost_core as core;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum MailError {
    #[error("no mail server found")]
    ServerNotFound,
    #[error("sign-in refused")]
    AuthFailed,
    #[error("connection is not encrypted")]
    Insecure,
    #[error("offline: {detail}")]
    Offline { detail: String },
    #[error("{detail}")]
    Other { detail: String },
}

impl From<core::Error> for MailError {
    fn from(e: core::Error) -> Self {
        match e {
            core::Error::ServerNotFound(_) => MailError::ServerNotFound,
            core::Error::AuthFailed => MailError::AuthFailed,
            core::Error::Insecure(_) => MailError::Insecure,
            core::Error::Offline(detail) => MailError::Offline { detail },
            e => MailError::Other { detail: e.to_string() },
        }
    }
}

type Result<T> = std::result::Result<T, MailError>;

#[derive(uniffi::Record)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub username: String,
    /// False for a shared mailbox.
    pub personal: bool,
    /// A position in the palette of the app.
    pub color: u8,
    pub in_unified: bool,
}

/// An account found while signing in, which the user can choose to add.
#[derive(Clone, uniffi::Record)]
pub struct FoundAccount {
    pub remote_id: String,
    pub name: String,
    pub personal: bool,
}

#[derive(uniffi::Record)]
pub struct InboxRow {
    pub account: i64,
    pub thread: String,
    /// The sender's name, or their address when there is no name.
    pub sender: String,
    pub subject: String,
    pub preview: String,
    pub received_at: i64,
    pub flagged: bool,
    pub has_attachment: bool,
    pub messages: u32,
}

#[derive(uniffi::Record)]
pub struct Message {
    pub id: String,
    pub sender: String,
    pub address: String,
    pub subject: String,
    pub preview: String,
    pub received_at: i64,
    pub loaded: bool,
    pub text: Option<String>,
    pub html: Option<String>,
}

/// Passwords, kept by the app in the Android Keystore or the Mac Keychain.
#[uniffi::export(with_foreign)]
pub trait Secrets: Send + Sync {
    fn load(&self, key: String) -> Option<String>;
    fn save(&self, key: String, secret: String);
    fn remove(&self, key: String);
}

#[derive(uniffi::Object)]
pub struct Undo(core::Undo);

/// A successful sign-in that has not been added to the app yet.
#[derive(uniffi::Object)]
pub struct SignIn {
    server: String,
    username: String,
    password: String,
    backend: Arc<core::JmapBackend>,
}

#[uniffi::export]
impl SignIn {
    pub fn accounts(&self) -> Vec<FoundAccount> {
        let found = |a: &core::RemoteAccount| FoundAccount {
            remote_id: a.id.clone(),
            name: a.name.clone(),
            personal: a.personal,
        };
        self.backend.accounts().iter().map(found).collect()
    }
}

/// Finds the mail server for an address, or checks the server the user typed.
#[uniffi::export]
pub fn find_server(address: String, server: Option<String>) -> Result<String> {
    Ok(core::discover(&address, server.as_deref())?.to_string())
}

#[uniffi::export]
pub fn sign_in(server: String, username: String, password: String) -> Result<Arc<SignIn>> {
    let backend = connect(&server, &username, &password)?;
    Ok(Arc::new(SignIn { server, username, password, backend }))
}

fn connect(server: &str, username: &str, password: &str) -> Result<Arc<core::JmapBackend>> {
    let url = url::Url::parse(server).map_err(|e| MailError::Other { detail: e.to_string() })?;
    let login = core::Credentials::Basic { username: username.into(), password: password.into() };
    Ok(Arc::new(core::JmapBackend::connect(&url, &login)?))
}

fn key(server: &str, username: &str) -> String {
    format!("{username} {server}")
}

#[derive(uniffi::Object)]
pub struct Mail {
    engine: core::Engine,
    secrets: Arc<dyn Secrets>,
    /// Open connections, by login.
    connections: Mutex<HashMap<String, Arc<core::JmapBackend>>>,
}

impl Mail {
    fn backend(&self, account: i64) -> Result<Arc<core::JmapBackend>> {
        let account = self.engine.accounts()?.into_iter().find(|a| a.id == account);
        let account = account.ok_or_else(|| MailError::Other { detail: "unknown account".into() })?;
        let key = key(&account.session_url, &account.username);
        if let Some(open) = self.connections().get(&key) {
            return Ok(open.clone());
        }
        let password = self.secrets.load(key.clone()).ok_or(MailError::AuthFailed)?;
        let backend = connect(&account.session_url, &account.username, &password)?;
        self.connections().insert(key, backend.clone());
        Ok(backend)
    }

    fn connections(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<core::JmapBackend>>> {
        self.connections.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[uniffi::export]
impl Mail {
    #[uniffi::constructor]
    pub fn open(path: String, secrets: Arc<dyn Secrets>) -> Result<Arc<Self>> {
        let engine = core::Engine::open(path.as_ref())?;
        Ok(Arc::new(Self { engine, secrets, connections: Mutex::default() }))
    }

    /// Adds one of the accounts a sign-in found and returns its id.
    pub fn add_account(
        &self,
        sign_in: &SignIn,
        remote_id: String,
        name: String,
        color: u8,
        in_unified: bool,
    ) -> Result<i64> {
        let remote = sign_in.backend.accounts().iter().find(|a| a.id == remote_id);
        let remote = remote.ok_or_else(|| MailError::Other { detail: "unknown account".into() })?;
        let key = key(&sign_in.server, &sign_in.username);
        self.secrets.save(key.clone(), sign_in.password.clone());
        self.connections().insert(key, sign_in.backend.clone());
        let id = self.engine.add_account(&sign_in.server, &sign_in.username, remote)?;
        self.engine.update_account(id, &name, color, in_unified)?;
        Ok(id)
    }

    /// Removes an account from this device, and its password once no account needs it.
    pub fn remove_account(&self, id: i64) -> Result<()> {
        let accounts = self.engine.accounts()?;
        self.engine.remove_account(id)?;
        let key_of = |a: &core::Account| key(&a.session_url, &a.username);
        if let Some(gone) = accounts.iter().find(|a| a.id == id).map(key_of)
            && !accounts.iter().any(|a| a.id != id && key_of(a) == gone)
        {
            self.connections().remove(&gone);
            self.secrets.remove(gone);
        }
        Ok(())
    }

    pub fn accounts(&self) -> Result<Vec<Account>> {
        let account = |a: core::Account| Account {
            id: a.id,
            name: a.name,
            username: a.username,
            personal: a.personal,
            color: a.color,
            in_unified: a.in_unified,
        };
        Ok(self.engine.accounts()?.into_iter().map(account).collect())
    }

    /// Conversations of one account, or of the unified inbox when `account` is null.
    pub fn inbox(&self, account: Option<i64>, seen: bool, offset: u32, limit: u32) -> Result<Vec<InboxRow>> {
        let section = if seen { core::Section::Seen } else { core::Section::New };
        let row = |r: core::InboxRow| InboxRow {
            account: r.account,
            thread: r.thread,
            sender: if r.from_name.is_empty() { r.from_address } else { r.from_name },
            subject: r.subject,
            preview: r.preview,
            received_at: r.received_at,
            flagged: r.flagged,
            has_attachment: r.has_attachment,
            messages: r.messages,
        };
        Ok(self.engine.inbox(account, section, offset, limit)?.into_iter().map(row).collect())
    }

    pub fn new_count(&self, account: Option<i64>) -> Result<u32> {
        Ok(self.engine.new_count(account)?)
    }

    /// What is stored of a conversation, oldest message first. Works offline.
    pub fn conversation(&self, account: i64, thread: String) -> Result<Vec<Message>> {
        let message = |m: core::Message| {
            let loaded = m.body.is_some();
            let body = m.body.unwrap_or_default();
            Message {
                id: m.id,
                sender: if m.from_name.is_empty() { m.from_address.clone() } else { m.from_name },
                address: m.from_address,
                subject: m.subject,
                preview: m.preview,
                received_at: m.received_at,
                loaded,
                text: body.text,
                html: body.html,
            }
        };
        Ok(self.engine.conversation(account, &thread)?.into_iter().map(message).collect())
    }

    /// Downloads a conversation. Uses the network.
    pub fn load_conversation(&self, account: i64, thread: String) -> Result<()> {
        let backend = self.backend(account)?;
        Ok(self.engine.load_conversation(account, &thread, &*backend)?)
    }

    pub fn mark_seen(&self, account: i64, thread: String, seen: bool) -> Result<()> {
        Ok(self.engine.mark_seen(account, &thread, seen)?)
    }

    /// Marks everything under New as seen.
    pub fn mark_all_seen(&self, account: Option<i64>) -> Result<()> {
        Ok(self.engine.mark_all_seen(account)?)
    }

    pub fn archive(&self, account: i64, thread: String) -> Result<Arc<Undo>> {
        Ok(Arc::new(Undo(self.engine.archive(account, &thread)?)))
    }

    pub fn delete(&self, account: i64, thread: String) -> Result<Arc<Undo>> {
        Ok(Arc::new(Undo(self.engine.delete(account, &thread)?)))
    }

    pub fn undo(&self, undo: &Undo) -> Result<()> {
        Ok(self.engine.undo(&undo.0)?)
    }

    /// Sends waiting actions and fetches changes. Uses the network.
    /// Returns true while there is older mail left: call again for the next page.
    pub fn sync(&self, account: i64) -> Result<bool> {
        let backend = self.backend(account)?;
        let result = self.engine.sync(account, &*backend);
        if matches!(result, Err(core::Error::AuthFailed)) {
            self.connections().clear(); // sign in afresh next time
        }
        Ok(result?)
    }
}
