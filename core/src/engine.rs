use crate::backend::*;
use crate::store::{Account, InboxRow, Message, NEW_ARCHIVE, Section, Store};
use crate::{Error, Result};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const PAGE: usize = 100;

/// Puts messages back where they were. Returned by archive and delete.
#[derive(Debug, Clone, PartialEq)]
pub struct Undo {
    account: i64,
    updates: Vec<(String, EmailUpdate)>,
}

pub struct Engine {
    /// Held only for short local work, never while waiting for the network.
    store: Mutex<Store>,
    /// One exchange at a time for each account, so an older answer cannot overwrite a
    /// newer one. Separate, so that a slow server does not hold up the others.
    syncing: Mutex<HashMap<i64, Arc<Mutex<()>>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Engine {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Self::with(Store::open(path)?))
    }

    pub fn in_memory() -> Result<Self> {
        Ok(Self::with(Store::in_memory()?))
    }

    fn with(store: Store) -> Self {
        Self { store: Mutex::new(store), syncing: Mutex::default() }
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        lock(&self.store)
    }

    /// Adds an account, or returns the existing one. The app keeps the password itself.
    pub fn add_account(&self, session_url: &str, username: &str, account: &RemoteAccount) -> Result<i64> {
        self.store().add_account(session_url, username, account)
    }

    pub fn accounts(&self) -> Result<Vec<Account>> {
        self.store().accounts()
    }

    pub fn update_account(&self, id: i64, name: &str, color: u8, in_unified: bool) -> Result<()> {
        self.store().update_account(id, name, color, in_unified)
    }

    /// Removes the account from this device. Nothing changes on the server.
    pub fn remove_account(&self, id: i64) -> Result<()> {
        self.store().remove_account(id)
    }

    pub fn inbox(&self, account: Option<i64>, section: Section, offset: u32, limit: u32) -> Result<Vec<InboxRow>> {
        self.store().inbox(account, section, offset, limit)
    }

    /// The number on an account's tab, or on the All tab for `None`.
    pub fn new_count(&self, account: Option<i64>) -> Result<u32> {
        self.store().new_count(account)
    }

    pub fn has_unsent_actions(&self, account: i64) -> Result<bool> {
        Ok(!self.store().pending(account)?.is_empty())
    }

    /// What is stored of a conversation, oldest message first.
    pub fn conversation(&self, account: i64, thread: &str) -> Result<Vec<Message>> {
        self.store().conversation(account, thread)
    }

    /// Downloads a conversation, after which it can be read offline.
    pub fn load_conversation(&self, account: i64, thread: &str, backend: &dyn Backend) -> Result<()> {
        let exchange = self.exchange_lock(account);
        let _one_at_a_time = lock(&exchange);
        let messages = backend.conversation(&self.remote_id(account)?, thread)?;
        self.store().save_conversation(account, &messages)
    }

    fn exchange_lock(&self, account: i64) -> Arc<Mutex<()>> {
        lock(&self.syncing).entry(account).or_default().clone()
    }

    fn remote_id(&self, account: i64) -> Result<String> {
        let found = self.accounts()?.into_iter().find(|a| a.id == account);
        Ok(found.ok_or(Error::UnknownAccount(account))?.remote_id)
    }

    pub fn mark_seen(&self, account: i64, thread: &str, seen: bool) -> Result<()> {
        let mut store = self.store();
        let updates: Vec<_> = store
            .thread_in_inbox(account, thread)?
            .into_iter()
            .filter(|(_, was, _)| *was != seen)
            .map(|(id, ..)| (id, EmailUpdate::Seen(seen)))
            .collect();
        store.enqueue(account, &updates)
    }

    /// Marks everything under New as seen, for one account or the unified inbox.
    pub fn mark_all_seen(&self, account: Option<i64>) -> Result<()> {
        for row in self.inbox(account, Section::New, 0, u32::MAX)? {
            self.mark_seen(row.account, &row.thread, true)?;
        }
        Ok(())
    }

    pub fn archive(&self, account: i64, thread: &str) -> Result<Undo> {
        self.move_thread(account, thread, |store, mut mailboxes| {
            let inbox = store.mailbox(account, Role::Inbox)?;
            mailboxes.retain(|m| Some(m) != inbox.as_ref());
            mailboxes.push(store.mailbox(account, Role::Archive)?.unwrap_or_else(|| NEW_ARCHIVE.into()));
            Ok(mailboxes)
        })
    }

    pub fn delete(&self, account: i64, thread: &str) -> Result<Undo> {
        self.move_thread(account, thread, |store, _| match store.mailbox(account, Role::Trash)? {
            Some(trash) => Ok(vec![trash]),
            None => Err(Error::Protocol("this account has no mailbox for deleted mail".into())),
        })
    }

    fn move_thread(
        &self,
        account: i64,
        thread: &str,
        target: impl Fn(&Store, Vec<String>) -> Result<Vec<String>>,
    ) -> Result<Undo> {
        let mut store = self.store();
        let (mut updates, mut undo) = (Vec::new(), Vec::new());
        for (id, _, mailboxes) in store.thread_in_inbox(account, thread)? {
            undo.push((id.clone(), EmailUpdate::Mailboxes(mailboxes.clone())));
            updates.push((id, EmailUpdate::Mailboxes(target(&store, mailboxes)?)));
        }
        store.enqueue(account, &updates)?;
        Ok(Undo { account, updates: undo })
    }

    pub fn undo(&self, undo: &Undo) -> Result<()> {
        self.store().enqueue(undo.account, &undo.updates)
    }

    /// Sends queued actions, then fetches what changed. Returns true while there is
    /// older mail left to load: call it again for the next page.
    pub fn sync(&self, account: i64, backend: &dyn Backend) -> Result<bool> {
        let exchange = self.exchange_lock(account);
        let _one_at_a_time = lock(&exchange);
        let remote = self.remote_id(account)?;

        self.push(account, &remote, backend)?;
        let mailboxes = backend.mailboxes(&remote)?;
        self.store().set_mailboxes(account, &mailboxes)?;

        let mut state = self.store().sync_state(account)?;
        if let Some(cursor) = &state.cursor {
            match backend.changes(&remote, cursor) {
                Ok(change) => self.store().save_change(account, &change)?,
                Err(Error::CursorExpired) => state.cursor = None,
                Err(e) => return Err(e),
            }
        }
        let first = state.cursor.is_none();
        if !first && state.complete {
            return Ok(false);
        }
        let inbox = mailboxes.iter().find(|m| m.role.as_deref() == Some(Role::Inbox.as_str()));
        let inbox = inbox.ok_or_else(|| Error::Protocol("this account has no inbox".into()))?;
        self.load_page(account, &remote, &inbox.id, if first { None } else { state.oldest }, first, backend)
    }

    fn load_page(
        &self,
        account: i64,
        remote: &str,
        inbox: &str,
        until: Option<i64>,
        first: bool,
        backend: &dyn Backend,
    ) -> Result<bool> {
        let mut limit = PAGE;
        loop {
            let page = backend.page(remote, inbox, until, limit)?;
            // Servers may send short pages, so only a page with nothing older is the last.
            let moved = page.emails.iter().any(|e| until.is_none_or(|until| e.received_at < until));
            if moved || page.emails.len() < limit {
                self.store().save_page(account, &page, first, !moved)?;
                return Ok(moved);
            }
            // Pages overlap by one second, and this whole page shares it. Ask for more.
            limit *= 2;
        }
    }

    fn push(&self, account: i64, remote: &str, backend: &dyn Backend) -> Result<()> {
        let mut pending = self.store().pending(account)?;
        if pending.is_empty() {
            return Ok(());
        }
        let is_new_archive = |m: &String| m == NEW_ARCHIVE;
        let needs_archive = |u: &EmailUpdate| matches!(u, EmailUpdate::Mailboxes(to) if to.iter().any(is_new_archive));
        if pending.iter().any(|p| needs_archive(&p.update)) {
            // Another device may have made one since.
            let archive = backend.mailboxes(remote)?.into_iter().find(|m| m.role.as_deref() == Some("archive"));
            let archive = match archive {
                Some(m) => m.id,
                None => match backend.create_mailbox(remote, "Archive", Role::Archive) {
                    // Not allowed here, which can happen in a shared mailbox. Leaving the
                    // placeholder makes the server reject the move, and the message returns.
                    Err(Error::Protocol(_)) => NEW_ARCHIVE.to_string(),
                    other => other?,
                },
            };
            for p in &mut pending {
                if let EmailUpdate::Mailboxes(to) = &mut p.update {
                    to.iter_mut().filter(|m| is_new_archive(m)).for_each(|m| *m = archive.clone());
                }
            }
        }
        let updates: Vec<_> = pending.iter().map(|p| (p.email.clone(), p.update.clone())).collect();
        let outcomes = backend.update(remote, &updates)?;
        let mut rejected = Vec::new();
        for (p, outcome) in pending.iter().zip(outcomes) {
            match outcome {
                Outcome::Later => break, // keep the order: later actions wait too
                Outcome::Done => self.store().finish(p.id)?,
                Outcome::Rejected(_) => {
                    self.store().finish(p.id)?;
                    rejected.push(p.email.clone());
                }
            }
        }
        // We showed the result early, so show what is really there.
        rejected.sort();
        rejected.dedup();
        if !rejected.is_empty() {
            let truth = backend.emails(remote, &rejected)?;
            let mut store = self.store();
            for id in rejected.iter().filter(|id| truth.iter().all(|e| e.id != **id)) {
                store.remove_email(account, id)?;
            }
            store.save_emails(account, &truth)?;
        }
        Ok(())
    }
}
