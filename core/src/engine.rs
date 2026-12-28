use crate::backend::*;
use crate::log::{note, went};
use crate::profile::{self, Held, hold};
use crate::invitation::{self, Answer, Event, Purpose};
use crate::rich::{has_layout, quote_to_html};
use crate::store::{CalendarMail, Account, Draft, DraftFile, DraftState, Found, InThread, InboxRow, Message, NEW_ARCHIVE, NewMail, Notice, Section, Sender, Snoozed, Sorting, Source, Store};
use crate::text::{Address, Query, forward_subject, html_to_text, join, parse_addresses, reply_subject};
use crate::unsubscribe::{self, Unsubscribe};
use crate::{Error, Result};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use crate::priority::{Priority, take_old_choices};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

const PAGE: usize = 100;
/// The files of a message together. Gmail and Yahoo take 25 MB, and others are often set to more.
pub(crate) const MOST_SENT: u64 = 25_000_000;

/// Takes back what was done to messages, such as archiving them.
#[derive(Debug, Clone, PartialEq)]
pub struct Undo {
    updates: Vec<(i64, Vec<(String, EmailUpdate)>)>,
}

impl Undo {
    /// Nothing was done.
    pub fn is_empty(&self) -> bool {
        self.updates.iter().all(|(_, updates)| updates.is_empty())
    }
}

pub struct Engine {
    /// Held only for short local work, never while waiting for the network.
    store: Mutex<Store>,
    /// Another connection for showing mail, which need not wait while a sync stores some.
    /// Missing when nothing is on disk.
    reader: Option<Mutex<Store>>,
    /// One exchange at a time for each account, so an older answer cannot overwrite a
    /// newer one. Separate, so that a slow server does not hold up the others.
    syncing: Mutex<HashMap<i64, Arc<Mutex<()>>>>,
    /// Ids that changed since the app started, from old to new. An [`Undo`] may have the old one.
    moved: Mutex<HashMap<(i64, String), String>>,
    /// Goes up when the searches that are running are no longer wanted.
    searches: AtomicU64,
    /// Whether Priority has taken every choice of the user into account.
    learned: AtomicBool,
    /// Drafts that are on screen, so nothing but the user may change them.
    pub(crate) on_screen: Mutex<HashSet<i64>>,
    /// Drafts on servers that cannot be shown here, so that they are not read again and again.
    pub(crate) passed_over: Mutex<HashSet<(i64, String)>>,
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Milliseconds since 1970.
pub(crate) fn now() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub(crate) fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// The messages to act on: those in the inbox, or when there are none, all that the conversation shows, except
/// what the user wrote from the addresses in `mine`.
fn at_hand(store: &Store, account: i64, thread: &str, mine: &[String]) -> Result<Vec<InThread>> {
    let here = store.thread_in(Role::Inbox, account, thread)?;
    if here.is_empty() { store.thread_shown(account, thread, mine) } else { Ok(here) }
}

/// The mailbox that a folder is in this account.
fn mailbox_of(store: &Store, account: i64, folder: &Folder) -> Result<Option<String>> {
    match folder {
        Folder::Role(role) => store.mailbox(account, *role),
        Folder::Own { account: of, mailbox } => Ok((*of == account).then(|| mailbox.clone())),
    }
}

/// The messages of a conversation that are in a folder.
fn at(store: &Store, account: i64, thread: &str, folder: &Folder) -> Result<Vec<InThread>> {
    mailbox_of(store, account, folder)?.map_or(Ok(Vec::new()), |mailbox| store.thread_at(account, thread, &mailbox))
}

/// A folder that the user made.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnFolder {
    pub account: i64,
    pub mailbox: String,
    pub name: String,
    /// How many of the folders before it this one is in.
    pub depth: u32,
}

fn own_folders(all: &[(i64, Mailbox)]) -> Vec<OwnFolder> {
    const ROLES: [Role; 6] = [Role::Inbox, Role::Archive, Role::Drafts, Role::Sent, Role::Trash, Role::Junk];
    let is_own = |m: &Mailbox| m.role.as_deref().is_none_or(|r| ROLES.iter().all(|own| own.as_str() != r) && !VIEWS.contains(&r));
    let parent = |account: i64, m: &Mailbox| all.iter().find(|(a, p)| *a == account && Some(&p.id) == m.parent.as_ref()).map(|(_, p)| p);
    let mut found = Vec::new();
    for (account, m) in all.iter().filter(|(_, m)| is_own(m)) {
        // From the top down to this one. A server that goes in circles gets no further than this.
        let mut path = vec![(m.name.to_lowercase(), m.id.clone())];
        let (mut depth, mut name, mut at) = (0, m.name.clone(), m);
        while let Some(p) = parent(*account, at).filter(|_| path.len() < 20) {
            if is_own(p) {
                depth += 1;
            } else {
                if p.role.as_deref() != Some("inbox") && depth == 0 {
                    name = format!("{} / {name}", p.name);
                }
                break;
            }
            path.insert(0, (p.name.to_lowercase(), p.id.clone()));
            at = p;
        }
        found.push(((*account, path), OwnFolder { account: *account, mailbox: m.id.clone(), name, depth }));
    }
    found.sort_by(|(a, _), (b, _)| a.cmp(b));
    found.into_iter().map(|(_, folder)| folder).collect()
}

/// An event in a message, and where the user stands with it.
#[derive(Debug, Clone, PartialEq)]
pub struct Invitation {
    pub event: Event,
    /// What the user answered.
    pub answer: Option<Answer>,
    /// It asks for an answer, and it is not too late.
    pub can_answer: bool,
    /// Another message of the conversation changed it.
    pub outdated: bool,
    /// The user invited the others.
    pub organized: bool,
}

impl Engine {
    pub fn open(path: &Path) -> Result<Self> {
        let store = Store::open(path)?; // first, because it may change the tables
        Ok(Self { reader: Some(Mutex::new(Store::open(path)?)), ..Self::with(store) })
    }

    pub fn in_memory() -> Result<Self> {
        Ok(Self::with(Store::in_memory()?))
    }

    fn with(store: Store) -> Self {
        Self { store: Mutex::new(store), reader: None, syncing: Mutex::default(), moved: Mutex::default(), searches: AtomicU64::new(0), learned: AtomicBool::new(true), on_screen: Mutex::default(), passed_over: Mutex::default() }
    }

    #[track_caller]
    pub(crate) fn store(&self) -> Held<'_, Store> {
        hold(&self.store, "storage")
    }

    #[track_caller]
    fn reader(&self) -> Held<'_, Store> {
        hold(self.reader.as_ref().unwrap_or(&self.store), "reading")
    }

    /// Adds an account, or returns the existing one. The app keeps the password itself.
    pub fn add_account(&self, session_url: &str, username: &str, account: &RemoteAccount) -> Result<i64> {
        self.store().add_account(session_url, username, account)
    }

    /// How much is stored, to understand how long things take.
    pub fn sizes(&self) -> Result<String> {
        self.reader().sizes()
    }

    pub fn accounts(&self) -> Result<Vec<Account>> {
        self.reader().accounts()
    }

    pub fn update_account(&self, id: i64, name: &str, color: u8, in_unified: bool) -> Result<()> {
        self.store().update_account(id, name, color, in_unified)
    }

    /// The name that recipients see, or an empty one for that of the server, and what stands below new messages.
    pub fn set_writing(&self, account: i64, sender_name: &str, signature: &str) -> Result<()> {
        let name = sender_name.split_whitespace().collect::<Vec<_>>().join(" ");
        self.store().set_writing(account, &name, signature.trim_matches(['\r', '\n']).trim_end())
    }

    /// Whether pictures in mail from this address are always loaded.
    pub fn shows_images(&self, email: &str) -> Result<bool> {
        self.reader().shows_images(email)
    }

    pub fn show_images(&self, email: &str, always: bool) -> Result<()> {
        self.store().show_images(email, always)
    }

    /// Whether Updates and Promotions are kept apart from the other new mail of an account.
    pub fn set_sorting(&self, account: i64, on: bool) -> Result<()> {
        self.store().set_sorting(account, on)
    }

    /// The groups that are kept apart from Primary, in all accounts that are sorted.
    pub fn categories(&self) -> Result<Vec<Category>> {
        self.reader().categories()
    }

    /// Keeps a group apart or not. When not, its mail is in Primary. Nothing is forgotten.
    pub fn show_category(&self, category: Category, on: bool) -> Result<()> {
        self.store().show_category(category, on)
    }

    /// Always puts mail from an address in one group, also what is here already. `None` ends that.
    pub fn sort_sender(&self, address: &str, category: Option<Category>) -> Result<()> {
        self.store().set_rule(address, category)
    }

    /// The group a conversation in the inbox is in. `None` when its account is not sorted.
    pub fn sorting(&self, account: i64, thread: &str) -> Result<Option<Sorting>> {
        self.reader().sorting(account, thread)
    }

    /// Removes the account from this device. Nothing changes on the server.
    pub fn remove_account(&self, id: i64) -> Result<()> {
        self.store().remove_account(id)
    }

    /// When each conversation that has been read was received, in seconds since 1970, in the order of `inbox`.
    pub fn seen_times(&self, accounts: &[i64], half: Option<bool>) -> Result<Vec<i64>> {
        self.reader().seen_times(accounts, half)
    }

    /// Conversations in the inboxes of these accounts, or in the unified inbox when there are none.
    pub fn inbox(&self, accounts: impl IntoIterator<Item = i64>, section: Section, offset: u32, limit: u32) -> Result<Vec<InboxRow>> {
        self.reader().inbox(&accounts.into_iter().collect::<Vec<_>>(), section, offset, limit)
    }

    /// Every conversation with new mail in these accounts, or in the unified inbox, and where it belongs.
    pub fn new_mail(&self, accounts: &[i64]) -> Result<Vec<NewMail>> {
        self.reader().new_mail(accounts)
    }

    /// The same as `new_count` or `new_count_by`, for each account that has any.
    pub fn new_counts(&self, priority: Option<bool>) -> Result<HashMap<i64, u32>> {
        let store = self.reader();
        let accounts: Vec<i64> = store.accounts()?.into_iter().map(|a| a.id).collect();
        let mut counts = HashMap::new();
        if !accounts.is_empty() {
            for n in store.new_counts(&accounts, false)? {
                if n.category == Category::Primary && priority.is_none_or(|p| p == n.priority) {
                    *counts.entry(n.account).or_default() += n.count;
                }
            }
        }
        Ok(counts)
    }

    fn count(&self, accounts: impl IntoIterator<Item = i64>, category: Category, priority: Option<bool>) -> Result<u32> {
        let counts = self.reader().new_counts(&accounts.into_iter().collect::<Vec<_>>(), true)?;
        Ok(counts.iter().filter(|n| n.category == category && priority.is_none_or(|p| p == n.priority)).map(|n| n.count).sum())
    }

    /// How much is new in these accounts, or in the unified inbox. Counts Primary mail only.
    pub fn new_count(&self, accounts: impl IntoIterator<Item = i64>) -> Result<u32> {
        self.new_count_in(accounts, Category::Primary)
    }

    pub fn new_count_in(&self, accounts: impl IntoIterator<Item = i64>, category: Category) -> Result<u32> {
        self.count(accounts, category, None)
    }

    /// How much is new in Priority, or in Other.
    pub fn new_count_by(&self, accounts: impl IntoIterator<Item = i64>, priority: bool) -> Result<u32> {
        self.count(accounts, Category::Primary, Some(priority))
    }

    // ---- Priority and Other ----

    /// Whether what matters is told apart in this account.
    pub fn set_priority(&self, account: i64, on: bool) -> Result<()> {
        self.store().set_priority(account, on)
    }

    /// Whether a conversation in the inbox matters. `None` when it is not sorted that way.
    pub fn priority(&self, account: i64, thread: &str) -> Result<Option<bool>> {
        self.reader().priority(account, thread)
    }

    /// Puts a conversation in Priority or Other at once. The next [`Engine::sort_by_priority`] learns from it.
    /// `None` leaves it to the model again. Returns what the user had chosen before.
    pub fn choose_priority(&self, account: i64, thread: &str, priority: Option<bool>) -> Result<Option<bool>> {
        let before = self.store().choose_priority(account, thread, priority)?;
        self.learned.store(false, Ordering::Relaxed);
        Ok(before)
    }

    /// Whether there is anything to do for [`Engine::sort_by_priority`]. Quick, and needs no model.
    pub fn needs_priority(&self) -> Result<bool> {
        Ok(!self.learned.load(Ordering::Relaxed) || !self.reader().unread_by_model(1)?.is_empty())
    }

    /// Lets the model read up to `limit` messages, and judges all recent mail by what the user chose.
    /// Returns true while there is more to read.
    pub fn sort_by_priority(&self, model: &Priority, limit: u32) -> Result<bool> {
        let start = Instant::now();
        self.learned.store(true, Ordering::Relaxed); // before looking, so that a choice made meanwhile is not missed
        let (mail, chosen) = {
            let store = self.reader();
            (store.unread_by_model(limit)?, store.choices_to_read()?)
        };
        let read = |texts: Vec<String>| model.read(&texts).map_err(|e| Error::Protocol(e.to_string()));
        let mut texts: Vec<String> = mail.iter().map(|(.., text)| text.clone()).collect();
        texts.extend(chosen.iter().map(|(_, text)| text.clone()));
        let mut meanings = read(texts)?;
        let of_choices = meanings.split_off(mail.len());
        let count = mail.len();
        let mail: Vec<_> = mail.into_iter().zip(meanings).map(|((account, id, _), m)| (account, id, m)).collect();
        let chosen: Vec<_> = chosen.into_iter().map(|(id, _)| id).zip(of_choices).collect();
        let (choices, understood) = {
            let mut store = self.store();
            store.save_meanings(&mail, &chosen)?;
            (store.priority_choices()?, store.understood()?)
        };
        let judged = model.judge(&choices, &understood);
        let changed: Vec<_> = understood.iter().zip(judged).filter(|(m, now)| m.priority != *now).map(|(m, now)| (m.account, m.email.as_str(), now)).collect();
        self.store().save_judged(&changed)?;
        note!("priority: read {count}, moved {}, learned from {} choices ({} ms)", changed.len(), choices.len(), start.elapsed().as_millis());
        Ok(count as u32 == limit)
    }

    /// Takes over what the user chose in the trial of version 0.6.0, which kept it beside the model.
    pub fn take_old_choices(&self, folder: &Path) -> Result<()> {
        take_old_choices(folder, |old| {
            self.store().add_old_choices(&old)?;
            self.learned.store(false, Ordering::Relaxed);
            Ok(())
        })
    }

    /// Forgets what the model has read and what the user chose.
    pub fn forget_priority(&self) -> Result<()> {
        self.store().forget_priority()
    }

    /// New mail to notify the user of, in every group. Mail read or moved in the meantime is not in it, so whatever
    /// is missing here should also disappear from the screen.
    pub fn notices(&self) -> Result<Vec<Notice>> {
        self.store().notices()
    }

    /// The user has seen that there is new mail, in one conversation or everywhere.
    pub fn clear_notices(&self, conversation: Option<(i64, &str)>) -> Result<()> {
        self.store().clear_notices(conversation)
    }

    pub fn has_unsent_actions(&self, account: i64) -> Result<bool> {
        Ok(!self.store().pending(account)?.is_empty())
    }

    /// What is stored of a conversation, oldest message first.
    pub fn conversation(&self, account: i64, thread: &str) -> Result<Vec<Message>> {
        self.reader().conversation(account, thread, None)
    }

    /// The messages of a conversation that are in Junk or in Trash, which [`Engine::conversation`] leaves out.
    pub fn conversation_in(&self, account: i64, thread: &str, role: Role) -> Result<Vec<Message>> {
        self.reader().conversation(account, thread, Some(role))
    }

    /// The folders the user made, in the order of a tree for each account.
    pub fn folders(&self) -> Result<Vec<OwnFolder>> {
        Ok(own_folders(&self.reader().mailboxes()?))
    }

    /// Conversations with mail in a folder, newest first. `reached` says for each account that has more mail there
    /// up to where it was downloaded, as [`Engine::load_folder`] returns it. Mail older than the latest of these is
    /// left out, because what comes later would fill gaps above mail already on screen. Only that of `accounts`, or
    /// with none given that of all.
    pub fn folder(&self, folder: &Folder, accounts: &[i64], reached: &HashMap<i64, i64>, limit: u32) -> Result<Vec<Found>> {
        let store = self.reader();
        let (mut mailboxes, role): (Vec<(i64, String)>, _) = match folder {
            Folder::Own { account, mailbox } => (vec![(*account, mailbox.clone())], None),
            Folder::Role(role) => {
                let all = store.mailboxes()?.into_iter().filter(|(_, m)| m.role.as_deref() == Some(role.as_str()));
                (all.map(|(account, m)| (account, m.id)).collect(), Some(*role))
            }
        };
        mailboxes.retain(|(account, _)| accounts.is_empty() || accounts.contains(account));
        store.folder(&mailboxes, role, reached.values().copied().max().unwrap_or(i64::MIN), limit)
    }

    /// Downloads the newest mail in a folder, or older mail, received at `until` at the latest. Returns the `until`
    /// for the next page, or nothing after the last.
    pub fn load_folder(&self, account: i64, folder: &Folder, until: Option<i64>, backend: &dyn Backend) -> Result<Option<i64>> {
        let exchange = self.exchange_lock(account);
        let _one_at_a_time = lock(&exchange);
        let Some(mailbox) = mailbox_of(&self.reader(), account, folder)? else { return Ok(None) };
        let remote = self.remote_id(account)?;
        let mut limit = PAGE;
        let (page, next) = loop {
            let page = backend.page(&remote, &mailbox, until, limit)?;
            // As in `load_page`, which says why.
            let oldest = page.emails.iter().map(|e| e.received_at).min().filter(|at| until.is_none_or(|until| *at < until));
            if oldest.is_some() || page.emails.len() < limit {
                break (page, oldest);
            }
            limit *= 2;
        };
        note!("  a page of {} from a folder", page.emails.len());
        // A sync does not notice when mail leaves some folders.
        let there: HashSet<&str> = page.emails.iter().map(|e| e.id.as_str()).collect();
        let mut gone = self.reader().ids_between(account, &mailbox, next, until)?;
        gone.retain(|id| !there.contains(id.as_str()));
        let gone = if gone.is_empty() { gone } else { backend.unwatched(&remote, &gone)? };
        let mut store = self.store();
        let waiting: HashSet<String> = store.pending(account)?.into_iter().map(|p| p.email).collect();
        for id in gone.iter().filter(|id| !waiting.contains(*id)) {
            store.remove_email(account, id)?;
        }
        store.save_emails(account, &page.emails)?;
        Ok(next)
    }

    /// Downloads a conversation, after which it can be read offline.
    pub fn load_conversation(&self, account: i64, thread: &str, backend: &dyn Backend) -> Result<()> {
        let exchange = self.exchange_lock(account);
        let _one_at_a_time = lock(&exchange);
        let known = self.store().ids_in(account, thread)?;
        let remote = self.remote_id(account)?;
        let mut messages = backend.conversation(&remote, thread, &known)?;
        self.fetch_calendars(account, &remote, &mut messages, backend)?;
        // A sync does not notice when these go away.
        let mut gone = backend.unwatched(&remote, &known)?;
        let mut store = self.store();
        let waiting = store.pending(account)?;
        gone.retain(|id| messages.iter().all(|(e, _)| e.id != *id) && waiting.iter().all(|p| p.email != *id));
        store.save_conversation(account, &messages, &gone)
    }

    /// Conversations with mail that has all of what [`Query`] reads in `words`, newest first, of every account. `found` is mail of which a
    /// server said that it has them, by [`Engine::search_server`]. What is stored here is searched for the rest.
    /// `names` is what the user calls people, by address in lower case.
    pub fn search(&self, words: &str, attached: bool, found: &HashMap<i64, Vec<String>>, names: &HashMap<String, String>, limit: u32) -> Result<Vec<Found>> {
        let query = Query::parse(words);
        if query.is_empty() && !attached { Ok(Vec::new()) } else { self.reader().search(&query, attached, found, names, limit) }
    }

    /// Lets the server search all mail of an account, and keeps what it finds. Returns the ids. This does not wait
    /// for a sync, which looks after most mail that is stored already, so that is left as it is.
    pub fn search_server(&self, account: i64, words: &str, attached: bool, limit: u32, backend: &dyn Backend) -> Result<Vec<String>> {
        let query = Query::parse(words);
        if query.is_empty() && !attached {
            return Ok(Vec::new());
        }
        let mut skip = Vec::new();
        for role in [Role::Junk, Role::Trash, Role::Drafts] {
            skip.extend(self.reader().mailbox(account, role)?);
        }
        let turn = self.searches.load(Ordering::Relaxed);
        let wanted = || self.searches.load(Ordering::Relaxed) == turn;
        let remote = self.remote_id(account)?;
        let emails = backend.search(&remote, &query, attached, &skip, limit as usize, &wanted)?;
        let ids: Vec<String> = emails.iter().map(|e| e.id.clone()).collect();
        let update = if wanted() { backend.unwatched(&remote, &ids)? } else { Vec::new() };
        self.store().add_emails(account, &emails, &update)?;
        Ok(ids)
    }

    /// Lets searches on the servers end early, because the user looks for something else now.
    pub fn stop_searching(&self) {
        self.searches.fetch_add(1, Ordering::Relaxed);
    }

    /// Downloads a file that came with a message, by its place in the list.
    pub fn attachment(&self, account: i64, thread: &str, email: &str, index: usize, backend: &dyn Backend) -> Result<Vec<u8>> {
        let store = self.reader();
        let mut messages = Vec::new();
        for only in [None, Some(Role::Junk), Some(Role::Trash)] {
            messages.extend(store.conversation(account, thread, only)?);
        }
        drop(store);
        let message = messages.into_iter().find(|m| m.id == email);
        let attachment = message.and_then(|m| m.body?.envelope.attachments.into_iter().nth(index));
        let attachment = attachment.ok_or_else(|| Error::Protocol("this message is no longer there".into()))?;
        backend.attachment(&self.remote_id(account)?, email, &attachment)
    }

    pub(crate) fn exchange_lock(&self, account: i64) -> Arc<Mutex<()>> {
        lock(&self.syncing).entry(account).or_default().clone()
    }

    pub(crate) fn remote_id(&self, account: i64) -> Result<String> {
        let found = self.accounts()?.into_iter().find(|a| a.id == account);
        Ok(found.ok_or(Error::UnknownAccount(account))?.remote_id)
    }

    /// Whether any of a conversation is in the inbox.
    pub fn in_inbox(&self, account: i64, thread: &str) -> Result<bool> {
        Ok(!self.reader().thread_in(Role::Inbox, account, thread)?.is_empty())
    }

    /// The addresses of an account, which are asked for before the storage is held.
    fn mine(&self, account: i64) -> Result<Vec<String>> {
        Ok(self.senders()?.into_iter().filter(|s| s.account == account).map(|s| s.email).collect())
    }

    pub fn mark_seen(&self, account: i64, thread: &str, seen: bool) -> Result<()> {
        let mine = self.mine(account)?;
        let mut store = self.store();
        let ids: Vec<String> = if seen {
            store.unread_in(account, thread)? // also what was archived unread
        } else {
            at_hand(&store, account, thread, &mine)?.into_iter().filter(|(_, seen, _)| *seen).map(|(id, ..)| id).collect()
        };
        let updates: Vec<_> = ids.into_iter().map(|id| (id, EmailUpdate::Seen(seen))).collect();
        store.enqueue(account, &updates)
    }

    /// Marks everything in a section as seen, for these accounts or the unified inbox.
    pub fn mark_all_seen(&self, accounts: impl IntoIterator<Item = i64>, section: Section) -> Result<Undo> {
        let new = self.inbox(accounts, section, 0, u32::MAX)?;
        self.mark_these_seen(&new.into_iter().map(|r| (r.account, r.thread)).collect::<Vec<_>>())
    }

    /// Undoing it only brings back what was new, so older mail of a conversation stays seen.
    pub fn mark_these_seen(&self, conversations: &[(i64, String)]) -> Result<Undo> {
        let start = Instant::now();
        let mut store = self.store();
        let mut all = Undo { updates: Vec::new() };
        for (account, thread) in conversations {
            let new = store.thread_in(Role::Inbox, *account, thread)?.into_iter().filter(|(_, seen, _)| !seen);
            all.updates.push((*account, new.map(|(id, ..)| (id, EmailUpdate::Seen(false))).collect()));
        }
        let ids = all.updates.iter().flat_map(|(account, updates)| updates.iter().map(|(id, _)| (*account, id.as_str(), &EmailUpdate::Seen(true))));
        store.enqueue_all(ids)?;
        note!("marked {} conversations as read ({} ms)", conversations.len(), start.elapsed().as_millis());
        Ok(all)
    }

    /// Takes a conversation out of the inbox until then, in milliseconds, or with `None` puts it back as it was.
    /// Only here: on the server it stays in the inbox. New mail in it brings it back early.
    pub fn snooze(&self, account: i64, thread: &str, until: Option<i64>) -> Result<()> {
        let store = self.store();
        store.snooze(account, thread, until)?;
        store.clear_notices(Some((account, thread)))
    }

    pub fn snoozed_until(&self, account: i64, thread: &str) -> Result<Option<i64>> {
        self.reader().snoozed_until(account, thread)
    }

    pub fn snoozed(&self) -> Result<Vec<Snoozed>> {
        self.reader().snoozed()
    }

    /// Brings back snoozed conversations whose time has come, as new mail. True when there were any.
    pub fn wake(&self) -> Result<bool> {
        if self.reader().first_awake()?.is_none_or(|first| first > now()) {
            return Ok(false);
        }
        let woken = self.store().wake(now())?;
        note!("{woken} snoozed conversations are back");
        Ok(woken > 0)
    }

    pub fn archive(&self, account: i64, thread: &str) -> Result<Undo> {
        self.move_messages(account, |store| store.thread_in(Role::Inbox, account, thread), |store, mut mailboxes| {
            let inbox = store.mailbox(account, Role::Inbox)?;
            mailboxes.retain(|m| Some(m) != inbox.as_ref());
            mailboxes.push(store.mailbox(account, Role::Archive)?.unwrap_or_else(|| NEW_ARCHIVE.into()));
            Ok(EmailUpdate::Mailboxes(mailboxes))
        })
    }

    /// Archives several conversations, which one undo brings back.
    pub fn archive_all(&self, conversations: &[(i64, String)]) -> Result<Undo> {
        let mut all = Undo { updates: Vec::new() };
        for (account, thread) in conversations {
            all.updates.extend(self.archive(*account, thread)?.updates);
        }
        Ok(all)
    }

    /// Moves a conversation to Trash, or only what the folder that it was opened `from` has of it.
    pub fn delete(&self, account: i64, thread: &str, from: Option<&Folder>) -> Result<Undo> {
        let trash = |store: &Store, _| match store.mailbox(account, Role::Trash)? {
            Some(trash) => Ok(EmailUpdate::Mailboxes(vec![trash])),
            None => Err(Error::Protocol("this account has no mailbox for deleted mail".into())),
        };
        let which = |store: &Store| {
            if let Some(from) = from {
                return at(store, account, thread, from);
            }
            for role in [Role::Inbox, Role::Junk] {
                let messages = store.thread_in(role, account, thread)?;
                if !messages.is_empty() {
                    return Ok(messages);
                }
            }
            store.thread_shown(account, thread, &[])
        };
        self.move_messages(account, which, trash)
    }

    /// Moves a conversation to another folder, or only what the folder that it was opened `from` has of it.
    pub fn move_to(&self, account: i64, thread: &str, from: Option<&Folder>, target: &Folder) -> Result<Undo> {
        let mine = self.mine(account)?;
        let mut store = self.store();
        let to = match (mailbox_of(&store, account, target)?, target) {
            (Some(to), _) => to,
            (None, Folder::Role(Role::Archive)) => NEW_ARCHIVE.into(),
            (None, _) => return Err(Error::Protocol("this folder is no longer there".into())),
        };
        let messages = match from {
            Some(from) => at(&store, account, thread, from)?,
            None => at_hand(&store, account, thread, &mine)?,
        };
        let source = mailbox_of(&store, account, from.unwrap_or(&Folder::Role(Role::Inbox)))?;
        let archive = store.mailbox(account, Role::Archive)?;
        let (mut updates, mut undo) = (Vec::new(), Vec::new());
        for (id, _, now) in messages {
            let is_in = |m: &Option<String>| m.as_ref().is_some_and(|m| now.contains(m));
            let mut remove = match &source {
                Some(source) if is_in(&Some(source.clone())) => vec![source.clone()],
                // Gmail keeps all mail there, beside the folders it is in.
                _ if is_in(&archive) && now.len() > 1 => Vec::new(),
                _ => now.clone(),
            };
            remove.retain(|m| *m != to);
            let add = if now.contains(&to) { Vec::new() } else { vec![to.clone()] };
            if add.is_empty() && remove.is_empty() {
                continue;
            }
            undo.push((id.clone(), EmailUpdate::Move { add: remove.clone(), remove: add.clone() }));
            updates.push((id, EmailUpdate::Move { add, remove }));
        }
        store.enqueue(account, &updates)?;
        if matches!(target, Folder::Role(Role::Inbox)) {
            store.snooze(account, thread, None)?; // the user wants to see it there
        }
        Ok(Undo { updates: vec![(account, undo)] })
    }

    /// Moves a conversation to Junk, or only what the folder that it was opened `from` has of it. The server's
    /// filter learns from it.
    pub fn mark_spam(&self, account: i64, thread: &str, from: Option<&Folder>) -> Result<Undo> {
        let mine = self.mine(account)?;
        let which = |store: &Store| {
            let Some(from) = from else { return at_hand(store, account, thread, &mine) };
            let mut messages = store.thread_shown(account, thread, &mine)?;
            let here = at(store, account, thread, from)?;
            messages.retain(|m| here.contains(m));
            Ok(messages)
        };
        self.move_messages(account, which, |store, _| match store.mailbox(account, Role::Junk)? {
            Some(junk) => Ok(EmailUpdate::Spam { spam: true, to: vec![junk] }),
            None => Err(Error::Protocol("this account has no mailbox for spam".into())),
        })
    }

    /// Moves a conversation from Junk to the inbox, or clears the suspicion when it is there.
    pub fn mark_not_spam(&self, account: i64, thread: &str) -> Result<Undo> {
        let inbox = |store: &Store, _| match store.mailbox(account, Role::Inbox)? {
            Some(inbox) => Ok(EmailUpdate::Spam { spam: false, to: vec![inbox] }),
            None => Err(Error::Protocol("this account has no inbox".into())),
        };
        let undo = self.move_messages(account, |store| store.thread_in(Role::Junk, account, thread), inbox)?;
        if !undo.is_empty() {
            self.store().snooze(account, thread, None)?;
            return Ok(undo);
        }
        let mine = self.mine(account)?;
        self.move_messages(account, |store| at_hand(store, account, thread, &mine), |_, to| Ok(EmailUpdate::Spam { spam: false, to }))
    }

    fn move_messages(
        &self,
        account: i64,
        which: impl Fn(&Store) -> Result<Vec<InThread>>,
        change: impl Fn(&Store, Vec<String>) -> Result<EmailUpdate>,
    ) -> Result<Undo> {
        let mut store = self.store();
        let (mut updates, mut undo) = (Vec::new(), Vec::new());
        for (id, _, mailboxes) in which(&store)? {
            let update = change(&store, mailboxes.clone())?;
            undo.push((id.clone(), match update {
                // The server has learned from it, so tell it the opposite.
                EmailUpdate::Spam { spam, .. } => EmailUpdate::Spam { spam: !spam, to: mailboxes },
                _ => EmailUpdate::Mailboxes(mailboxes),
            }));
            updates.push((id, update));
        }
        store.enqueue(account, &updates)?;
        Ok(Undo { updates: vec![(account, undo)] })
    }

    pub fn undo(&self, undo: &Undo) -> Result<()> {
        let mut store = self.store();
        let all = undo.updates.iter().flat_map(|(account, updates)| updates.iter().map(|(id, u)| (*account, self.id_now(*account, id), u)));
        let all: Vec<_> = all.collect();
        store.enqueue_all(all.iter().map(|(account, id, update)| (*account, id.as_str(), *update)))
    }

    fn id_now(&self, account: i64, id: &str) -> String {
        let moved = lock(&self.moved);
        let mut now = id.to_string();
        while let Some(next) = moved.get(&(account, now.clone())) {
            now = next.clone();
        }
        now
    }

    /// Asks the sender of a message to send no more. When that takes a message, it waits to be sent
    /// like any other, and the next sync takes it along. Uses the network.
    pub fn unsubscribe(&self, account: i64, thread: &str, email: &str) -> Result<()> {
        let message = self.conversation(account, thread)?.into_iter().find(|m| m.id == email);
        let envelope = message.and_then(|m| m.body).unwrap_or_default().envelope;
        match envelope.unsubscribe {
            Some(Unsubscribe::OneClick { url }) => unsubscribe::one_click(&url),
            Some(Unsubscribe::Mail { to, subject, body }) => {
                let senders = self.senders()?;
                let here = || senders.iter().filter(|s| s.account == account);
                // The list knows the address it was sent to.
                let to_me = |s: &&Sender| envelope.to.iter().chain(&envelope.cc).any(|a| same(&a.email, &s.email));
                let from = here().find(to_me).or_else(|| here().next());
                let from = from.ok_or_else(|| Error::Protocol("this account cannot send mail".into()))?;
                let draft = self.start_draft(from, None, "", |d| {
                    d.to = to.clone();
                    d.subject = subject.clone();
                    d.body = body.clone();
                })?;
                self.send_later(&draft, Duration::ZERO)
            }
            Some(Unsubscribe::Page { .. }) | None => Err(Error::Protocol("this has to be done on a web page".into())),
        }
    }

    // ---- Invitations ----

    /// Adds the calendar files to messages just downloaded.
    fn fetch_calendars(&self, account: i64, remote: &str, messages: &mut [(Email, Body)], backend: &dyn Backend) -> Result<()> {
        const LARGEST: u64 = 300_000;
        for (email, body) in messages {
            let files = || body.envelope.attachments.iter().filter(|a| a.size <= LARGEST);
            let named = |a: &&Attachment| a.kind.eq_ignore_ascii_case("application/ics") || a.name.to_ascii_lowercase().ends_with(".ics");
            let Some(file) = files().find(|a| a.kind.eq_ignore_ascii_case("text/calendar")).or_else(|| files().find(named)) else { continue };
            let known = self.reader().calendar_in(account, &email.id)?;
            body.envelope.calendar = match known {
                Some(known) => Some(known),
                // The message can be read without. Opening it again tries once more.
                None => backend.attachment(remote, &email.id, file).ok().map(|data| String::from_utf8_lossy(&data).trim_start_matches('\u{feff}').to_string()),
            };
        }
        Ok(())
    }

    /// The events that messages of one conversation tell of, in the same order.
    pub fn invitations(&self, account: i64, messages: &[Message]) -> Result<Vec<Option<Invitation>>> {
        let events: Vec<Option<Event>> = messages.iter().map(|m| invitation::read(m.body.as_ref()?.envelope.calendar.as_deref()?)).collect();
        if events.iter().all(Option::is_none) {
            return Ok(events.into_iter().map(|_| None).collect());
        }
        let mine = self.mine(account)?;
        let is_me = |a: &Address| mine.iter().any(|m| same(m, &a.email));
        let now = now();
        // An update, a cancellation or an answer has another subject, which makes it a conversation of its own for many servers.
        let known = self.reader().calendars(account)?.into_iter().filter_map(|m| Some((invitation::read(&m.calendar)?, m)));
        let known: Vec<(Event, CalendarMail)> = known.collect();
        let mut invitations = Vec::new();
        for (message, event) in messages.iter().zip(&events) {
            let Some(event) = event else {
                invitations.push(None);
                continue;
            };
            let others = || known.iter().filter(|(e, m)| !e.uid.is_empty() && e.uid == event.uid && m.id != message.id);
            let outdated = matches!(event.purpose, Purpose::Request | Purpose::Notice)
                && others().any(|(e, m)| match e.purpose {
                    // Of this one, or of the whole series.
                    Purpose::Cancelled => (e.occurrence == event.occurrence || e.occurrence.is_empty()) && (e.sequence, m.received_at) >= (event.sequence, message.received_at),
                    Purpose::Request | Purpose::Notice => e.occurrence == event.occurrence && e.sequence > event.sequence,
                    Purpose::Answer | Purpose::Counter => false,
                });
            // From here, or sent with another program. The newest counts.
            let here = self.reader().invitation_answer(account, event)?;
            let sent = others().filter(|(e, m)| {
                let from_me = mine.iter().any(|a| same(a, &m.from));
                e.purpose == Purpose::Answer && from_me && e.occurrence == event.occurrence && e.sequence == event.sequence
            });
            let sent = sent.filter_map(|(e, m)| Some((e.people.first()?.answer?, m.received_at)));
            let noted = event.people.iter().find(|p| is_me(&p.address)).and_then(|p| p.answer);
            let organized = event.organizer.as_ref().is_some_and(is_me);
            let asks = event.purpose == Purpose::Request && !organized && event.organizer.is_some() && !event.uid.is_empty();
            let over = event.end.max(event.start) < now && event.rule.is_empty() && !event.all_day || event.end + 86_400_000 < now && event.rule.is_empty();
            invitations.push(Some(Invitation {
                answer: here.into_iter().chain(sent).max_by_key(|(_, at)| *at).map(|(answer, _)| answer).or(noted),
                can_answer: asks && !outdated && !over,
                outdated,
                organized,
                event: event.clone(),
            }));
        }
        Ok(invitations)
    }

    /// Tells the one who invited whether the user comes. The message waits to be sent like any other, and the next sync takes it along.
    pub fn answer_invitation(&self, account: i64, thread: &str, email: &str, answer: Answer, subject: &str, text: &str) -> Result<()> {
        let message = self.conversation(account, thread)?.into_iter().find(|m| m.id == email);
        let gone = || Error::Protocol("there is no invitation to answer".into());
        let envelope = message.and_then(|m| m.body).ok_or_else(gone)?.envelope;
        let calendar = envelope.calendar.clone().ok_or_else(gone)?;
        let event = invitation::read(&calendar).ok_or_else(gone)?;
        let organizer = event.organizer.clone().ok_or_else(gone)?;
        let senders = self.senders()?;
        let invited = |s: &&Sender| s.account == account && event.people.iter().any(|p| same(&p.address.email, &s.email));
        let from = match senders.iter().find(invited) {
            Some(from) => from,
            None => answer_from(&senders, account, &organizer.email, &envelope)?,
        };
        let me = Address { name: from.name.clone(), email: from.email.clone() };
        let calendar = invitation::answer(&calendar, &me, answer).ok_or_else(gone)?;
        let mut references = envelope.references;
        references.extend(envelope.message_id.iter().cloned());
        // Without the thread, so that it is not taken for a reply that was begun.
        let source = Source { account, thread: String::new(), email: email.into(), in_reply_to: envelope.message_id, references };
        let draft = self.start_draft(from, Some(&source), "", |d| {
            d.to = join(std::slice::from_ref(&organizer));
            d.subject = subject.into();
            d.body = text.into();
        })?;
        self.store().answer_invitation(&draft, &event, answer, &calendar, now() / 1000)?;
        self.send_later(&draft, Duration::ZERO)
    }

    // ---- Writing ----

    /// Every address the user can write from. The first one of an account is its own.
    pub fn senders(&self) -> Result<Vec<Sender>> {
        let store = self.reader();
        let (accounts, mut senders) = (store.accounts()?, store.identities()?);
        drop(store);
        // The user name when it is an address, and otherwise the first one the server lists.
        let mut own_addresses: Vec<(i64, String)> = Vec::new();
        for a in &accounts {
            let mut here = senders.iter().filter(|s| s.account == a.id);
            let named = here.clone().find(|s| a.personal && same(&s.email, &a.username));
            own_addresses.extend(named.or(here.next()).map(|s| (a.id, s.identity.clone())));
        }
        let own = |s: &Sender| own_addresses.iter().any(|(account, identity)| *account == s.account && *identity == s.identity);
        senders.sort_by_key(|s| (s.account, !own(s)));
        // Stalwart also lets the members of a shared mailbox write as it from their own account.
        // When the mailbox is here too, the message belongs there.
        let elsewhere: Vec<_> = senders.iter().filter(|s| own(s)).map(|s| (s.account, s.email.clone())).collect();
        senders.retain(|s| own(s) || !elsewhere.iter().any(|(account, email)| *account != s.account && same(email, &s.email)));
        Ok(senders)
    }

    /// Starts an empty message from `account`, or from the first account that can send.
    pub fn new_draft(&self, account: Option<i64>) -> Result<Draft> {
        let senders = self.senders()?;
        let from = senders.iter().find(|s| Some(s.account) == account).or(senders.first());
        let from = from.ok_or_else(|| Error::Protocol("no account can send mail".into()))?;
        let signature = self.signature(from.account)?;
        self.start_draft(from, None, "", |d| d.body = signature.clone())
    }

    /// Starts an answer to the newest message of a conversation, or returns the one already begun. An answer to
    /// `all` then gets the people who are missing in it.
    /// `intro` writes the line above the quote from the sender and the time.
    pub fn reply(&self, account: i64, thread: &str, all: bool, intro: impl Fn(&str, i64) -> String) -> Result<Draft> {
        let begun = {
            let store = self.store(); // held, so that a sync does not remove it before it is on screen
            let begun = store.drafts()?.into_iter().find(|(d, _)| {
                d.draft.state == DraftState::Writing && d.source.as_ref().is_some_and(|s| s.account == account && s.thread == thread)
            });
            let begun = begun.map(|(d, _)| d.draft);
            if let Some(begun) = &begun {
                lock(&self.on_screen).insert(begun.id);
            }
            begun
        };
        if let Some(begun) = begun.as_ref().filter(|_| !all) {
            return Ok(begun.clone());
        }
        let message = self.conversation(account, thread)?.pop();
        let message = message.ok_or_else(|| Error::Protocol("there is no message to answer".into()))?;
        let body = message.body.clone().unwrap_or_default();
        let envelope = body.envelope;

        let senders = self.senders()?;
        let mine = |a: &Address| senders.iter().any(|s| same(&s.email, &a.email));
        let here = || senders.iter().filter(|s| s.account == account);
        let author = Address { name: message.from_name.clone(), email: message.from_address.clone() };
        let from = answer_from(&senders, account, &author.email, &envelope)?;

        // Mail between two of the user's own accounts is answered like any other.
        let from_here = here().any(|s| same(&s.email, &author.email));
        let mut to = if from_here && !envelope.to.is_empty() {
            envelope.to.clone() // following up on one's own message
        } else if envelope.reply_to.is_empty() {
            vec![author.clone()]
        } else {
            envelope.reply_to.clone()
        };
        let mut cc = Vec::new();
        if all {
            to.extend(envelope.to.iter().filter(|a| !mine(a)).cloned());
            cc.extend(envelope.cc.iter().filter(|a| !mine(a)).cloned());
        }
        let mut known: Vec<String> = Vec::new();
        let mut first_time = |a: &Address| {
            let email = a.email.to_lowercase();
            !known.contains(&email) && { known.push(email); true }
        };
        to.retain(&mut first_time);
        cc.retain(&mut first_time);

        if let Some(mut begun) = begun {
            let there = [&begun.to, &begun.cc, &begun.bcc].map(|field| field.to_lowercase());
            let add = |field: &mut String, people: Vec<Address>| {
                let missing: Vec<Address> = people.into_iter().filter(|a| !there.iter().any(|f| f.contains(&a.email.to_lowercase()))).collect();
                if !missing.is_empty() {
                    let written = field.trim().trim_end_matches(',').to_string();
                    *field = if written.is_empty() { join(&missing) } else { format!("{written}, {}", join(&missing)) };
                }
            };
            add(&mut begun.to, to);
            add(&mut begun.cc, cc);
            self.save_draft(&begun)?;
            return Ok(begun);
        }

        let mut references = envelope.references;
        references.extend(envelope.message_id.iter().cloned());
        let source = Source {
            account,
            thread: thread.into(),
            email: message.id.clone(),
            in_reply_to: envelope.message_id,
            references,
        };
        let layout = body.html.clone().filter(|html| has_layout(html));
        let quote = readable(body.text, body.html, &message.preview);
        let name = if author.name.is_empty() { &author.email } else { &author.name };
        let signature = self.signature(from.account)?;
        let intro = if quote.is_empty() { String::new() } else { intro(name, message.received_at) };
        // Without text, there is nothing in it that an answer could be about.
        let layout = layout.filter(|_| !quote.is_empty()).map(|html| quote_to_html(&intro, "", Some(&html), false));
        self.start_draft(from, Some(&source), &layout.unwrap_or_default(), |d| {
            d.body = signature.clone();
            d.to = join(&to);
            d.cc = join(&cc);
            d.subject = reply_subject(&message.subject);
            d.quote_intro = intro.clone();
            d.quote = quote.clone();
        })
    }

    /// Starts a message that passes another one on. Its files are not in it yet: [`Engine::attach`] adds them.
    /// `intro` writes what stands above the text, from the message and the people it was sent to.
    pub fn forward(&self, account: i64, thread: &str, email: &str, intro: impl Fn(&Message, &str) -> String) -> Result<Draft> {
        let message = self.conversation(account, thread)?.into_iter().find(|m| m.id == email);
        let gone = || Error::Protocol("this message is no longer there".into());
        let message = message.ok_or_else(gone)?;
        let body = message.body.clone().ok_or_else(gone)?;
        let senders = self.senders()?;
        let from = answer_from(&senders, account, &message.from_address, &body.envelope)?;
        let layout = body.html.clone().filter(|html| has_layout(html));
        let quote = readable(body.text, body.html, &message.preview);
        let intro = intro(&message, &join(&body.envelope.to));
        let signature = self.signature(from.account)?;
        let layout = layout.map(|html| quote_to_html(&intro, "", Some(&html), true));
        self.start_draft(from, None, &layout.unwrap_or_default(), |d| {
            d.body = signature.clone();
            d.subject = forward_subject(&message.subject);
            d.quote_intro = intro.clone();
            d.quote = quote.clone();
            d.forwarded = true;
        })
    }

    fn account(&self, id: i64) -> Result<Option<Account>> {
        Ok(self.reader().accounts()?.into_iter().find(|a| a.id == id))
    }

    /// What the text of a new message begins with: room to write, then the signature.
    fn signature(&self, account: i64) -> Result<String> {
        let signature = self.account(account)?.map(|a| a.signature).unwrap_or_default();
        Ok(if signature.is_empty() { signature } else { format!("\n\n{signature}") })
    }

    fn start_draft(&self, from: &Sender, source: Option<&Source>, layout: &str, fill: impl Fn(&mut Draft)) -> Result<Draft> {
        let now = now();
        let mut draft = Draft {
            id: 0,
            account: from.account,
            identity: from.identity.clone(),
            to: String::new(),
            cc: String::new(),
            bcc: String::new(),
            subject: String::new(),
            body: String::new(),
            styles: Vec::new(),
            quote_intro: String::new(),
            quote: String::new(),
            quote_formatted: !layout.is_empty(),
            forwarded: false,
            files: Vec::new(),
            on_server: false,
            formatted: false,
            updated_at: now / 1000,
            state: DraftState::Writing,
            send_at: None,
            error: None,
        };
        fill(&mut draft);
        draft.id = self.store().add_draft(&draft, layout, source, now / 1000)?;
        lock(&self.on_screen).insert(draft.id);
        Ok(draft)
    }

    /// Newest first, with the messages that wait to be sent.
    pub fn drafts(&self) -> Result<Vec<Draft>> {
        Ok(self.reader().drafts()?.into_iter().map(|(d, _)| d.draft).collect())
    }

    pub fn save_draft(&self, draft: &Draft) -> Result<()> {
        self.store().save_draft(draft, now() / 1000)
    }

    /// The most that [`Engine::attach`] takes, for all files of a message together.
    pub const MOST_SENT: u64 = MOST_SENT;

    /// Adds a copy of a file to a draft. It goes with the draft: when that is sent or discarded, so is the file.
    pub fn attach(&self, draft: i64, name: &str, kind: &str, data: &[u8]) -> Result<DraftFile> {
        self.store().attach(draft, &file_name(name), file_kind(kind), data, MOST_SENT)
    }

    pub fn detach(&self, file: i64) -> Result<()> {
        self.store().detach(file)
    }

    /// Deletes a draft here, and at the next sync on the server.
    pub fn discard_draft(&self, id: i64) -> Result<()> {
        self.close_draft(id);
        let mut store = self.store();
        store.withdraw_answer(id)?;
        store.remove_draft(id)
    }

    /// Saves a draft and lets it go out after `delay`, which leaves time for [`Engine::take_back`].
    pub fn send_later(&self, draft: &Draft, delay: Duration) -> Result<()> {
        let mut recipients = 0;
        for field in [&draft.to, &draft.cc, &draft.bcc] {
            recipients += parse_addresses(field).map_err(Error::BadAddress)?.len();
        }
        if recipients == 0 {
            return Err(Error::NoRecipient);
        }
        self.close_draft(draft.id);
        let mut store = self.store();
        store.save_draft(draft, now() / 1000)?;
        store.queue_draft(draft.id, now() + delay.as_millis() as i64)
    }

    /// Changes when a waiting message goes out, in milliseconds. False when it is gone, or may be on its way.
    pub fn reschedule(&self, id: i64, at: i64) -> Result<bool> {
        self.store().reschedule_draft(id, at)
    }

    /// When there is something to do next for [`Engine::wake`] or [`Engine::send_waiting`], in milliseconds. Leaves out
    /// messages that are due already, which may have to wait for a connection.
    pub fn next_due(&self) -> Result<Option<i64>> {
        let store = self.reader();
        Ok(store.drafts()?.into_iter().filter_map(|(_, send_at)| send_at.filter(|at| *at > now())).chain(store.first_awake()?).min())
    }

    /// Turns a waiting message back into a draft. Returns `None` when it is already gone.
    pub fn take_back(&self, id: i64) -> Result<Option<Draft>> {
        let find = |store: &Store| Ok::<_, Error>(store.drafts()?.into_iter().map(|(d, _)| d).find(|d| d.draft.id == id));
        let mut store = self.store();
        let Some(mut waiting) = find(&store)? else { return Ok(None) };
        let exchange = self.exchange_lock(waiting.draft.account);
        let _one_at_a_time;
        if waiting.tried {
            // It may be on its way at this moment, so wait for the outcome.
            drop(store);
            _one_at_a_time = lock(&exchange);
            store = self.store();
            match find(&store)? {
                Some(still_here) => waiting = still_here,
                None => return Ok(None),
            }
        }
        if waiting.draft.state == DraftState::Waiting {
            store.reopen_draft(id, None)?;
        }
        lock(&self.on_screen).insert(id);
        Ok(Some(Draft { state: DraftState::Writing, send_at: None, ..waiting.draft }))
    }

    /// Accounts with messages to send, and how long until the first of them is due.
    pub fn waiting_to_send(&self) -> Result<Vec<(i64, Duration)>> {
        let mut found: Vec<(i64, Duration)> = Vec::new();
        for (waiting, send_at) in self.store().drafts()? {
            let Some(send_at) = send_at else { continue };
            let wait = Duration::from_millis((send_at - now()).max(0) as u64);
            match found.iter_mut().find(|(account, _)| *account == waiting.draft.account) {
                Some((_, first)) => *first = wait.min(*first),
                None => found.push((waiting.draft.account, wait)),
            }
        }
        Ok(found)
    }

    /// Sends the messages of an account that are due. Part of [`Engine::sync`] too.
    pub fn send_waiting(&self, account: i64, backend: &dyn Backend) -> Result<()> {
        let exchange = self.exchange_lock(account);
        let _one_at_a_time = lock(&exchange);
        let remote = self.remote_id(account)?;
        self.send_due(account, &remote, backend)?;
        self.sync_drafts(account, &remote, &backend.mailboxes(&remote)?, backend)
    }

    /// People the user has mail from, for completing an address.
    pub fn people(&self, start: &str) -> Result<Vec<Address>> {
        let start = start.trim();
        if start.is_empty() { Ok(Vec::new()) } else { self.store().people(start, 5) }
    }

    /// People who wrote mail that is here, in this account or in any, for completing the sender in a search. The
    /// name or address has a word starting with `start`, or the address is in `named`, in lower case. Without a
    /// `start`, it is everyone but the user. Those with the most mail come first.
    pub fn authors(&self, start: &str, account: Option<i64>, named: &[String]) -> Result<Vec<Address>> {
        self.reader().authors(start.trim(), account, named, 6)
    }

    /// The caller holds the exchange lock.
    fn send_due(&self, account: i64, remote: &str, backend: &dyn Backend) -> Result<()> {
        let mut due = self.store().drafts()?;
        due.retain(|(d, send_at)| d.draft.account == account && send_at.is_some_and(|at| at <= now()));
        if due.is_empty() {
            return Ok(());
        }
        due.sort_by_key(|(_, send_at)| *send_at);
        let mailboxes = backend.mailboxes(remote)?;
        let mailbox = |name: &str, role: Role| match mailboxes.iter().find(|m| m.role.as_deref() == Some(role.as_str())) {
            Some(m) => Ok(m.id.clone()),
            None => backend.create_mailbox(remote, name, role),
        };
        let (drafts, sent) = (mailbox("Drafts", Role::Drafts)?, mailbox("Sent", Role::Sent)?);
        let identities = backend.identities(remote)?;
        let own_name = self.account(account)?.map(|a| a.sender_name).filter(|name| !name.is_empty());
        let domain = |from: &Identity| from.email.rsplit('@').next().unwrap_or_default().to_string();
        for (waiting, _) in due {
            let draft = &waiting.draft;
            let Some(from) = identities.iter().find(|i| i.id == draft.identity) else {
                self.store().reopen_draft(draft.id, Some("this sender address no longer exists"))?;
                continue;
            };
            let mail = Outgoing {
                message_id: format!("{}@{}", waiting.message_id, domain(from)),
                identity: from.id.clone(),
                from: Address { name: own_name.as_ref().unwrap_or(&from.name).clone(), email: from.email.clone() },
                ..self.outgoing(&waiting, &|field| parse_addresses(field).map_err(Error::BadAddress))?
            };
            if !self.store().begin_sending(&waiting)? {
                continue;
            }
            let result = backend.send(remote, &mail, &drafts, &sent, waiting.tried);
            note!("  message sent: {}", match &result {
                Ok(Outcome::Rejected(why)) => format!("refused: {why}"),
                Ok(Outcome::Later) => "the server asks to try later".into(),
                other => went(other),
            });
            match result {
                Ok(Outcome::Done | Outcome::Moved(_)) => self.store().remove_draft(draft.id)?,
                Ok(Outcome::Later) => {}
                Ok(Outcome::Rejected(why)) | Err(Error::Protocol(why)) => self.store().reopen_draft(draft.id, Some(&why))?,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Sends queued actions, then fetches what changed. Returns true while there is
    /// older mail left to load: call it again for the next page.
    pub fn sync(&self, account: i64, backend: &dyn Backend) -> Result<bool> {
        let exchange = self.exchange_lock(account);
        let _one_at_a_time = lock(&exchange);
        let _timing = profile::time(|| format!("sync of account {account}"));
        note!("sync of account {account}");
        let start = Instant::now();
        let more = self.sync_now(account, backend);
        let result = more.as_ref().map_or_else(|e| format!("failed: {e}"), |more| format!("done, more to load: {more}"));
        note!("sync of account {account} {result} ({} ms)", start.elapsed().as_millis());
        more
    }

    fn sync_now(&self, account: i64, backend: &dyn Backend) -> Result<bool> {
        let remote = self.remote_id(account)?;
        self.send_due(account, &remote, backend)?;
        self.push(account, &remote, backend)?;
        let mailboxes = backend.mailboxes(&remote)?;
        self.store().set_mailboxes(account, &mailboxes)?;
        match backend.identities(&remote) {
            Ok(identities) => self.store().set_identities(account, &identities)?,
            Err(Error::Protocol(_)) => {} // reading mail works without
            Err(e) => return Err(e),
        }

        let mut state = self.store().sync_state(account)?;
        if let Some(cursor) = &state.cursor {
            let known = self.store().known(account)?;
            match backend.changes(&remote, cursor, &known, state.oldest.filter(|_| !state.complete)) {
                Ok(change) => {
                    note!("  {} changed, {} gone", change.changed.len(), change.removed.len());
                    self.store().save_change(account, &change)?;
                }
                Err(Error::CursorExpired) => {
                    note!("  the server cannot say what changed, so this starts over");
                    state.cursor = None;
                }
                Err(e) => return Err(e),
            }
        }
        let first = state.cursor.is_none();
        let mailbox = |role: Role| mailboxes.iter().find(|m| m.role.as_deref() == Some(role.as_str()));
        let mut more = false;
        if first || !state.complete {
            let inbox = mailbox(Role::Inbox).ok_or_else(|| Error::Protocol("this account has no inbox".into()))?;
            more = self.load_page(account, &remote, &inbox.id, if first { None } else { state.oldest }, first, backend)?;
        }
        more |= self.sort_older(account, &remote, backend)?;
        let sent_to_read = self.store().sync_state(account)?.sent_to_read;
        if let Some(sent) = mailbox(Role::Sent).filter(|_| sent_to_read > 0) {
            let written = match backend.written(&remote, &sent.id, sent_to_read) {
                Err(Error::Protocol(_)) => Vec::new(), // sorting only gets a little worse
                other => other?,
            };
            self.store().save_written(account, &written)?;
        }
        if !more || self.has_changed_drafts(account)? {
            self.sync_drafts(account, &remote, &mailboxes, backend)?;
        }
        Ok(more)
    }

    /// Asks again about mail stored before there were groups. Until then it counts as Primary.
    /// Returns true while there is more of it.
    fn sort_older(&self, account: i64, remote: &str, backend: &dyn Backend) -> Result<bool> {
        let unsorted = self.store().unsorted(account, 5 * PAGE)?;
        if !unsorted.is_empty() {
            let emails = backend.emails(remote, &unsorted)?;
            self.store().save_sorted(account, &unsorted, &emails)?;
        }
        Ok(unsorted.len() == 5 * PAGE)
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
            note!("  a page of {}", page.emails.len());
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
        let needs_archive = |u: &EmailUpdate| match u {
            EmailUpdate::Mailboxes(to) => to.iter().any(is_new_archive),
            EmailUpdate::Move { add, remove } => add.iter().chain(remove).any(is_new_archive),
            _ => false,
        };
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
                let mailboxes = match &mut p.update {
                    EmailUpdate::Mailboxes(to) => vec![to],
                    EmailUpdate::Move { add, remove } => vec![add, remove],
                    _ => vec![],
                };
                mailboxes.into_iter().flatten().filter(|m| is_new_archive(m)).for_each(|m| *m = archive.clone());
            }
        }
        let updates: Vec<_> = pending.iter().map(|p| (p.email.clone(), p.update.clone())).collect();
        let outcomes = backend.update(remote, &updates)?;
        let (mut rejected, mut done) = (Vec::new(), Vec::new());
        note!("  sent {} changes", updates.len());
        for (p, outcome) in pending.iter().zip(outcomes) {
            match outcome {
                Outcome::Later => break, // keep the order: later actions wait too
                Outcome::Done => done.push(p.id),
                Outcome::Moved(to) => {
                    let mut store = self.store(); // held, so that an undo has the right id
                    let from = self.id_now(account, &p.email);
                    store.finish(&[p.id])?;
                    if from != to {
                        store.rename_email(account, &from, &to)?;
                        lock(&self.moved).insert((account, from), to);
                    }
                }
                Outcome::Rejected(why) => {
                    note!("  a change was refused: {why}");
                    done.push(p.id);
                    rejected.push(self.id_now(account, &p.email));
                }
            }
        }
        self.store().finish(&done)?;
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

/// The address to answer a message from: the one it was sent from or to, if that is the user's own.
fn answer_from<'a>(senders: &'a [Sender], account: i64, author: &str, envelope: &Envelope) -> Result<&'a Sender> {
    let here = || senders.iter().filter(|s| s.account == account);
    let to_me = |s: &&Sender| envelope.to.iter().chain(&envelope.cc).any(|a| same(&a.email, &s.email));
    let from = here().find(|s| same(&s.email, author)).or_else(|| here().find(to_me)).or_else(|| here().next());
    from.or(senders.first()).ok_or_else(|| Error::Protocol("no account can send mail".into()))
}

pub(crate) fn readable(text: Option<String>, html: Option<String>, preview: &str) -> String {
    match (text, html) {
        (Some(text), _) => text.replace('\r', "").trim().to_string(),
        (None, Some(html)) => html_to_text(&html),
        (None, None) => preview.to_string(),
    }
}

/// What the phone says a file is, unless it cannot be written in a message. Mail in mail would need another encoding.
pub(crate) fn file_kind(kind: &str) -> &str {
    let word = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-._".contains(&b));
    match kind.split_once('/') {
        Some((group, sort)) if word(group) && word(sort) && !["message", "multipart"].contains(&group.to_ascii_lowercase().as_str()) => kind,
        _ => "application/octet-stream",
    }
}

/// A name for a file that is safe to use and to show, whatever the sender wrote.
pub fn file_name(name: &str) -> String {
    // Some characters are not seen, and can make a name look as if it ended in something else.
    let odd = |c: char| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}');
    let name: String = name.chars().filter(|c| !odd(*c)).map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let name = name.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let (stem, end) = name.rsplit_once('.').filter(|(_, end)| end.len() <= 10).map_or((name, String::new()), |(stem, end)| (stem, format!(".{end}")));
    // File systems count bytes.
    let mut stem = stem.to_string();
    while stem.len() + end.len() > 120 {
        stem.pop();
    }
    if stem.is_empty() { "file".to_string() + &end } else { stem + &end }
}
