//! Local storage. Holds the server's state with pending actions already applied,
//! so the screens never wait for the network.

use crate::priority::{Choice, OldChoice, Priority, Understood};
use crate::backend::*;
use crate::invitation::{Answer, Event};
use crate::rich::{Span, tidy};
use crate::text::{Address, Query};
use crate::{Error, Result};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Stands for an archive mailbox that does not exist on the server yet.
pub(crate) const NEW_ARCHIVE: &str = "hauspost:new-archive";

const SCHEMA: &str = "
CREATE TABLE account (
    id INTEGER PRIMARY KEY,
    session_url TEXT NOT NULL,
    username TEXT NOT NULL,
    remote_id TEXT NOT NULL,
    name TEXT NOT NULL,
    personal INTEGER NOT NULL,
    color INTEGER NOT NULL DEFAULT 0,
    in_unified INTEGER NOT NULL DEFAULT 1,
    cursor TEXT,             -- sync position, null before the first sync
    oldest INTEGER,          -- the inbox is complete back to this moment
    complete INTEGER NOT NULL DEFAULT 0,
    UNIQUE (session_url, username, remote_id)
);
CREATE TABLE mailbox (
    account INTEGER NOT NULL REFERENCES account ON DELETE CASCADE,
    id TEXT NOT NULL, name TEXT NOT NULL, parent TEXT, role TEXT,
    PRIMARY KEY (account, id)
) WITHOUT ROWID;
CREATE TABLE email (
    account INTEGER NOT NULL REFERENCES account ON DELETE CASCADE,
    id TEXT NOT NULL, thread TEXT NOT NULL,
    from_name TEXT NOT NULL, from_address TEXT NOT NULL,
    subject TEXT NOT NULL, preview TEXT NOT NULL,
    received_at INTEGER NOT NULL,
    seen INTEGER NOT NULL, flagged INTEGER NOT NULL, has_attachment INTEGER NOT NULL,
    PRIMARY KEY (account, id)
) WITHOUT ROWID;
CREATE TABLE body (
    account INTEGER NOT NULL, email TEXT NOT NULL, text TEXT, html TEXT,
    PRIMARY KEY (account, email),
    FOREIGN KEY (account, email) REFERENCES email ON DELETE CASCADE
) WITHOUT ROWID;
CREATE INDEX email_thread ON email (account, thread);
CREATE TABLE email_mailbox (
    account INTEGER NOT NULL, email TEXT NOT NULL, mailbox TEXT NOT NULL,
    PRIMARY KEY (account, email, mailbox),
    FOREIGN KEY (account, email) REFERENCES email ON DELETE CASCADE
) WITHOUT ROWID;
CREATE INDEX mailbox_email ON email_mailbox (account, mailbox);
CREATE TABLE pending (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account INTEGER NOT NULL REFERENCES account ON DELETE CASCADE,
    email TEXT NOT NULL,
    action TEXT NOT NULL
);
PRAGMA user_version = 1;
";

/// Steps from each released version to the next. Never change one that has been released.
const MIGRATIONS: [&str; 15] = ["
ALTER TABLE email ADD COLUMN possible_spam INTEGER NOT NULL DEFAULT 0;
ALTER TABLE body ADD COLUMN envelope TEXT; -- null for messages downloaded before this version
CREATE TABLE identity (
    account INTEGER NOT NULL REFERENCES account ON DELETE CASCADE,
    id TEXT NOT NULL, name TEXT NOT NULL, email TEXT NOT NULL,
    PRIMARY KEY (account, id)
) WITHOUT ROWID;
CREATE TABLE draft (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account INTEGER NOT NULL REFERENCES account ON DELETE CASCADE,
    identity TEXT NOT NULL,
    recipients TEXT NOT NULL, cc TEXT NOT NULL, bcc TEXT NOT NULL, -- as typed
    subject TEXT NOT NULL, body TEXT NOT NULL,
    quote_intro TEXT NOT NULL, quote TEXT NOT NULL,
    source TEXT,              -- the message it answers, as JSON
    updated_at INTEGER NOT NULL,
    send_at INTEGER,          -- in milliseconds, null while it is being written
    message_id TEXT NOT NULL,
    tried INTEGER NOT NULL DEFAULT 0, -- an attempt to send it began
    error TEXT
);
PRAGMA user_version = 2;
", "
-- For notifications: 1 when it has just arrived, 2 once the user was told, 0 when there is no need.
ALTER TABLE email ADD COLUMN fresh INTEGER NOT NULL DEFAULT 0;
CREATE INDEX email_fresh ON email (account) WHERE fresh > 0;
PRAGMA user_version = 3;
", "
-- A group of the inbox. Null for mail stored before there were any, until the server is asked again.
ALTER TABLE email ADD COLUMN category INTEGER;
CREATE INDEX email_unsorted ON email (account) WHERE category IS NULL;
ALTER TABLE account ADD COLUMN sorting INTEGER NOT NULL DEFAULT 1;
-- How many of the newest sent messages still have to be looked at, to learn whom the user writes to.
ALTER TABLE account ADD COLUMN sent_to_read INTEGER NOT NULL DEFAULT 1000;
CREATE TABLE written_to (
    address TEXT NOT NULL COLLATE NOCASE,
    account INTEGER NOT NULL REFERENCES account ON DELETE CASCADE,
    PRIMARY KEY (address, account)
) WITHOUT ROWID;
CREATE TABLE written_in ( -- conversations
    account INTEGER NOT NULL REFERENCES account ON DELETE CASCADE,
    thread TEXT NOT NULL,
    PRIMARY KEY (account, thread)
) WITHOUT ROWID;
CREATE TABLE sender_rule ( -- what the user chose
    address TEXT PRIMARY KEY COLLATE NOCASE,
    category INTEGER NOT NULL
) WITHOUT ROWID;
PRAGMA user_version = 4;
", "
-- Which group mail of each group appears in: Primary, for one that the user turned off.
CREATE TABLE shown_category (category INTEGER PRIMARY KEY, shown_as INTEGER NOT NULL);
INSERT INTO shown_category VALUES (0, 0), (1, 1), (2, 2);
PRAGMA user_version = 5;
", "
-- Priority and Other. What is not in here yet counts as Other.
CREATE TABLE meaning (
    account INTEGER NOT NULL, email TEXT NOT NULL,
    numbers BLOB NOT NULL,   -- what the model made of the message
    priority INTEGER NOT NULL,
    PRIMARY KEY (account, email),
    FOREIGN KEY (account, email) REFERENCES email ON DELETE CASCADE
) WITHOUT ROWID;
CREATE TABLE priority_choice ( -- what the user chose, to learn from
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account INTEGER NOT NULL REFERENCES account ON DELETE CASCADE,
    thread TEXT NOT NULL,
    priority INTEGER NOT NULL,
    known INTEGER NOT NULL,
    numbers BLOB,            -- null until the model has read it
    UNIQUE (account, thread)
);
ALTER TABLE account ADD COLUMN priority INTEGER NOT NULL DEFAULT 1;
PRAGMA user_version = 6;
", "
-- The lists on screen, without going through all mail.
CREATE INDEX email_unseen ON email (account, thread, received_at) WHERE seen = 0;
CREATE INDEX email_time ON email (account, received_at DESC, id);
PRAGMA user_version = 7;
", "
CREATE INDEX meaning_matters ON meaning (account, email) WHERE priority = 1;
PRAGMA user_version = 8;
", "
CREATE TABLE draft_file (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    draft INTEGER NOT NULL REFERENCES draft ON DELETE CASCADE,
    name TEXT NOT NULL, kind TEXT NOT NULL, size INTEGER NOT NULL,
    data BLOB NOT NULL -- last, so that a list of files does not read it
);
CREATE INDEX draft_file_draft ON draft_file (draft);
PRAGMA user_version = 9;
", "
ALTER TABLE draft ADD COLUMN forwarded INTEGER NOT NULL DEFAULT 0;
PRAGMA user_version = 10;
", "
ALTER TABLE email ADD COLUMN recipients TEXT; -- null for messages stored before this version
PRAGMA user_version = 11;
", "
ALTER TABLE account ADD COLUMN sender_name TEXT NOT NULL DEFAULT ''; -- empty for the one the server has
ALTER TABLE account ADD COLUMN signature TEXT NOT NULL DEFAULT '';
CREATE TABLE image_sender (email TEXT PRIMARY KEY) WITHOUT ROWID; -- in lower case
PRAGMA user_version = 12;
", "
-- Drafts on the server. A draft there never changes: another version of it has another id.
ALTER TABLE draft ADD COLUMN remote TEXT;                          -- the version on the server
ALTER TABLE draft ADD COLUMN revision INTEGER NOT NULL DEFAULT 1;  -- goes up with every change
ALTER TABLE draft ADD COLUMN stored INTEGER NOT NULL DEFAULT 0;    -- the revision that is on the server
ALTER TABLE draft ADD COLUMN storing INTEGER NOT NULL DEFAULT 0;   -- it went to the server, which did not answer yet
ALTER TABLE draft ADD COLUMN formatted INTEGER NOT NULL DEFAULT 0;
CREATE TABLE draft_gone ( -- to be deleted on the server
    account INTEGER NOT NULL REFERENCES account ON DELETE CASCADE,
    remote TEXT NOT NULL,
    PRIMARY KEY (account, remote)
) WITHOUT ROWID;
PRAGMA user_version = 13;
", "
-- Conversations that the user put off. Asleep, one is in no list of the inbox. It wakes when its time comes or an answer
-- arrives. Those that came back on time stay here until they are read, because the inbox shows them by that time.
CREATE TABLE snooze (
    account INTEGER NOT NULL REFERENCES account ON DELETE CASCADE,
    thread TEXT NOT NULL,
    until INTEGER NOT NULL, -- in milliseconds
    asleep INTEGER NOT NULL DEFAULT 1,
    PRIMARY KEY (account, thread)
) WITHOUT ROWID;
PRAGMA user_version = 14;
", "
ALTER TABLE draft ADD COLUMN styles TEXT NOT NULL DEFAULT '[]';   -- the formatting of the body
ALTER TABLE draft ADD COLUMN quote_html TEXT NOT NULL DEFAULT ''; -- the quote and what stands above it, if it has a layout
PRAGMA user_version = 15;
", "
ALTER TABLE draft ADD COLUMN calendar TEXT; -- an answer to an invitation, for calendars
CREATE TABLE invitation (                   -- what the user answered
    account INTEGER NOT NULL REFERENCES account ON DELETE CASCADE,
    uid TEXT NOT NULL, occurrence TEXT NOT NULL,
    sequence INTEGER NOT NULL, answer TEXT NOT NULL,
    answered_at INTEGER NOT NULL,           -- in seconds since 1970
    draft INTEGER,                          -- the message that says so
    PRIMARY KEY (account, uid, occurrence)
) WITHOUT ROWID;
CREATE INDEX body_calendar ON body (account) WHERE json_extract(envelope, '$.calendar') IS NOT NULL;
PRAGMA user_version = 16;
"];

/// How many choices to learn from.
const MOST_CHOICES: u32 = 300;
/// How much of the unread mail of each account the model reads, and of the rest: the newest messages, and none
/// that is much older than the newest. An inbox can have thousands, and reading takes power.
const MOST_READ: u32 = 200;
const READ_DAYS: i64 = 30;

#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub id: i64,
    pub session_url: String,
    pub username: String,
    pub remote_id: String,
    pub name: String,
    /// False for a shared mailbox.
    pub personal: bool,
    /// A position in the palette of the app.
    pub color: u8,
    /// Whether its mail appears in the All tab.
    pub in_unified: bool,
    /// Whether Updates and Promotions are kept apart. Otherwise all its mail is Primary.
    pub sorting: bool,
    /// Whether what matters is told apart from the rest. Otherwise all its mail counts as Priority.
    pub priority: bool,
    /// The name that recipients see. Empty for the one the server has.
    pub sender_name: String,
    /// Stands below what is written. Empty for none.
    pub signature: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    /// Primary mail only.
    New,
    /// The part of `New` that matters, and the rest of it.
    Priority,
    Other,
    /// New mail in Updates.
    Updates,
    /// New mail in Promotions.
    Promotions,
    /// Whatever has been read, of every group.
    Seen,
    /// The part of `Seen` that matters, and the rest of it, with everything outside Primary.
    SeenPriority,
    SeenOther,
}

/// One conversation in the inbox, described by its newest message.
#[derive(Debug, Clone, PartialEq)]
pub struct InboxRow {
    pub account: i64,
    pub thread: String,
    pub from_name: String,
    pub from_address: String,
    pub subject: String,
    pub preview: String,
    pub received_at: i64,
    pub flagged: bool,
    pub has_attachment: bool,
    /// How many messages of the conversation are in the inbox.
    pub messages: u32,
    pub possible_spam: bool,
}

/// A conversation with new mail to notify the user of, described by its newest new message.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub account: i64,
    pub thread: String,
    pub from_name: String,
    pub from_address: String,
    pub subject: String,
    pub preview: String,
    pub received_at: i64,
    pub possible_spam: bool,
    /// How many of its messages are new.
    pub messages: u32,
    /// Something arrived since the last time this was asked.
    pub alert: bool,
    pub category: Category,
    /// Whether it matters. `None` until the model has read it.
    pub priority: Option<bool>,
    /// The user had snoozed it, so it is back rather than new.
    pub is_back: bool,
}

/// A conversation that is not in the inbox until a time, in milliseconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Snoozed {
    pub row: InboxRow,
    pub seen: bool,
    pub until: i64,
}

/// Where a conversation is, and what the user can change about it.
#[derive(Debug, Clone, PartialEq)]
pub struct Sorting {
    pub category: Category,
    /// The address of the newest message that is not the user's own.
    pub sender: String,
    /// Where the user wants the mail of this sender.
    pub rule: Option<Category>,
}

/// One message of an open conversation.
#[derive(Debug, Clone, PartialEq)]
pub struct CalendarMail {
    pub id: String,
    pub from: String,
    pub received_at: i64,
    pub calendar: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub id: String,
    pub from_name: String,
    pub from_address: String,
    pub subject: String,
    pub preview: String,
    pub received_at: i64,
    pub seen: bool,
    pub flagged: bool,
    pub possible_spam: bool,
    pub has_attachment: bool,
    /// `None` until it has been downloaded.
    pub body: Option<Body>,
}

/// An address the user can write from.
#[derive(Debug, Clone, PartialEq)]
pub struct Sender {
    pub account: i64,
    pub identity: String,
    /// The name of the person, which recipients see.
    pub name: String,
    pub email: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftState {
    Writing,
    /// It goes out at the next chance.
    Waiting,
}

/// A file attached to a draft.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftFile {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub size: u64,
}

/// A message being written, or waiting to be sent.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    pub id: i64,
    pub account: i64,
    pub identity: String,
    /// The address fields hold what the user typed, valid or not.
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub body: String,
    /// The formatting of the body.
    pub styles: Vec<Span>,
    /// Stands above the quoted message, such as "Nora wrote:".
    pub quote_intro: String,
    pub quote: String,
    /// The quote is sent with its layout, of which `quote` is only the text. Saving the draft does not change this.
    pub quote_formatted: bool,
    /// The quote is a message passed on, not one being answered. Saving the draft does not change this.
    pub forwarded: bool,
    /// Changed by [`crate::Engine::attach`] and [`crate::Engine::detach`], never by saving the draft.
    pub files: Vec<DraftFile>,
    /// The server has a version of it, which other programs show. Saving does not change this, nor the next.
    pub on_server: bool,
    /// Another program wrote it with more formatting than is here.
    pub formatted: bool,
    pub updated_at: i64,
    pub state: DraftState,
    /// When it goes out, in milliseconds, while it waits for that. Saving does not change this.
    pub send_at: Option<i64>,
    /// Why it was not sent.
    pub error: Option<String>,
}

/// The message a draft answers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Source {
    pub account: i64,
    pub thread: String,
    pub email: String,
    pub in_reply_to: Vec<String>,
    pub references: Vec<String>,
}

pub(crate) struct Waiting {
    pub draft: Draft,
    pub message_id: String,
    pub tried: bool,
    pub source: Option<Source>,
    pub remote: Option<String>,
    pub revision: i64,
    pub stored: i64,
    pub storing: bool,
}

impl Waiting {
    /// It says something that the server does not know. One that nobody wrote anything in has revision 0.
    pub fn is_changed(&self) -> bool {
        self.revision > self.stored
    }
}

pub(crate) struct SyncState {
    pub cursor: Option<String>,
    pub oldest: Option<i64>,
    pub complete: bool,
    pub sent_to_read: u32,
}

pub(crate) struct Pending {
    pub id: i64,
    pub email: String,
    pub update: EmailUpdate,
}

pub(crate) struct Store(Connection);

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::prepare(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(mut db: Connection) -> Result<Self> {
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "journal_size_limit", 4_000_000)?; // attached files would leave it large
        db.pragma_update(None, "foreign_keys", true)?;
        if db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? == 0 {
            let tx = db.transaction()?;
            tx.execute_batch(SCHEMA)?;
            tx.commit()?;
        }
        let version: u32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        for step in MIGRATIONS.iter().skip(version as usize - 1) {
            let tx = db.transaction()?;
            tx.execute_batch(step)?;
            tx.commit()?;
        }
        Ok(Self(db))
    }

    pub fn add_account(&self, session_url: &str, username: &str, a: &RemoteAccount) -> Result<i64> {
        Ok(self.0.query_row(
            "INSERT INTO account (session_url, username, remote_id, name, personal) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT DO UPDATE SET personal = excluded.personal RETURNING id",
            params![session_url, username, a.id, a.name, a.personal],
            |r| r.get(0),
        )?)
    }

    pub fn accounts(&self) -> Result<Vec<Account>> {
        let mut q = self.0.prepare(
            "SELECT id, session_url, username, remote_id, name, personal, color, in_unified, sorting, priority, sender_name, signature FROM account ORDER BY id",
        )?;
        let rows = q.query_map([], |r| {
            Ok(Account {
                id: r.get(0)?,
                session_url: r.get(1)?,
                username: r.get(2)?,
                remote_id: r.get(3)?,
                name: r.get(4)?,
                personal: r.get(5)?,
                color: r.get(6)?,
                in_unified: r.get(7)?,
                sorting: r.get(8)?,
                priority: r.get(9)?,
                sender_name: r.get(10)?,
                signature: r.get(11)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn update_account(&self, id: i64, name: &str, color: u8, in_unified: bool) -> Result<()> {
        let sql = "UPDATE account SET name = ?, color = ?, in_unified = ? WHERE id = ?";
        self.0.execute(sql, params![name, color, in_unified, id])?;
        Ok(())
    }

    pub fn set_writing(&self, account: i64, sender_name: &str, signature: &str) -> Result<()> {
        self.0.execute("UPDATE account SET sender_name = ?, signature = ? WHERE id = ?", params![sender_name, signature, account])?;
        Ok(())
    }

    /// Whether pictures in mail from this address are always loaded.
    pub fn shows_images(&self, email: &str) -> Result<bool> {
        let mut q = self.0.prepare_cached("SELECT EXISTS (SELECT 1 FROM image_sender WHERE email = ?)")?;
        Ok(q.query_row([email.to_lowercase()], |r| r.get(0))?)
    }

    pub fn show_images(&self, email: &str, always: bool) -> Result<()> {
        let sql = if always { "INSERT OR IGNORE INTO image_sender (email) VALUES (?)" } else { "DELETE FROM image_sender WHERE email = ?" };
        self.0.execute(sql, [email.to_lowercase()])?;
        Ok(())
    }

    pub fn set_sorting(&self, account: i64, on: bool) -> Result<()> {
        self.0.execute("UPDATE account SET sorting = ? WHERE id = ?", params![on, account])?;
        Ok(())
    }

    pub fn set_priority(&self, account: i64, on: bool) -> Result<()> {
        self.0.execute("UPDATE account SET priority = ? WHERE id = ?", params![on, account])?;
        Ok(())
    }

    /// Whether a conversation in the inbox matters. `None` when it is not sorted that way.
    pub fn priority(&self, account: i64, thread: &str) -> Result<Option<bool>> {
        let mut q = self.0.prepare_cached(&format!(
            "SELECT coalesce({}, 0) FROM email WHERE account = ? AND thread = ? AND {IN_INBOX} AND {} = 0
                 AND (SELECT priority FROM account WHERE id = email.account) LIMIT 1",
            thread_priority("email"), thread_category("email")
        ))?;
        Ok(q.query_row(params![account, thread], |r| r.get(0)).optional()?)
    }

    /// Remembers where the user wants a conversation, or forgets it. Returns what they had chosen before.
    pub fn choose_priority(&mut self, account: i64, thread: &str, priority: Option<bool>) -> Result<Option<bool>> {
        let tx = self.0.transaction()?;
        let before = tx.query_row("SELECT priority FROM priority_choice WHERE account = ? AND thread = ?", params![account, thread], |r| r.get(0)).optional()?;
        tx.execute("DELETE FROM priority_choice WHERE account = ? AND thread = ?", params![account, thread])?;
        if priority.is_some() {
            tx.execute(
                &format!("INSERT INTO priority_choice (account, thread, priority, known, numbers)
                 SELECT email.account, email.thread, ?, {}, m.numbers FROM email LEFT JOIN meaning m ON m.account = email.account AND m.email = email.id
                 WHERE email.account = ? AND email.thread = ? AND {IN_INBOX} ORDER BY m.numbers IS NULL, received_at DESC, id LIMIT 1", known("email")),
                params![priority, account, thread],
            )?;
        }
        tx.execute("DELETE FROM priority_choice WHERE id NOT IN (SELECT id FROM priority_choice ORDER BY id DESC LIMIT ?)", [MOST_CHOICES])?;
        tx.commit()?;
        Ok(before)
    }

    pub fn add_old_choices(&mut self, old: &[OldChoice]) -> Result<()> {
        let tx = self.0.transaction()?;
        for c in old {
            tx.execute(
                "INSERT OR IGNORE INTO priority_choice (account, thread, priority, known, numbers) SELECT id, ?, ?, ?, ? FROM account WHERE id = ?",
                params![c.thread, c.priority, c.known, to_blob(&c.meaning), c.account],
            )?;
        }
        Ok(tx.commit()?)
    }

    /// Mail the model should read next, unread mail first and the newest first: account, id and text. Of a conversation, only the newest message.
    pub fn unread_by_model(&self, limit: u32) -> Result<Vec<(i64, String, String)>> {
        let mut newest = self.0.prepare_cached(&format!(
            "SELECT email.id, thread, received_at, EXISTS (SELECT 1 FROM meaning x WHERE x.account = email.account AND x.email = email.id)
             FROM email WHERE account = ?1 AND seen = ?2 AND {IN_INBOX}
                 AND received_at >= (SELECT max(received_at) FROM email WHERE account = ?1) - {READ_DAYS} * 86400
             ORDER BY received_at DESC, id LIMIT {MOST_READ}"
        ))?;
        let mut waiting: Vec<(bool, i64, i64, String)> = Vec::new();
        for account in self.accounts()?.into_iter().filter(|a| a.priority) {
            let mut threads = HashSet::new();
            for seen in [false, true] {
                let rows = newest.query_map(params![account.id, seen], |r| Ok((r.get(0)?, r.get::<_, String>(1)?, r.get(2)?, r.get(3)?)))?;
                for row in rows {
                    let (id, thread, received_at, read): (String, _, i64, bool) = row?;
                    if threads.insert(thread) && !read {
                        waiting.push((!seen, received_at, account.id, id));
                    }
                }
            }
        }
        waiting.sort_by(|a, b| b.cmp(a));
        let mut text = self.0.prepare_cached(&format!(
            "SELECT CASE WHEN from_name = '' THEN from_address ELSE from_name END, subject, preview FROM email WHERE account = ? AND id = ? AND {} = 0",
            thread_category("email")
        ))?;
        let mut found = Vec::new();
        for (_, _, account, id) in waiting {
            if found.len() == limit as usize {
                break;
            }
            let read = |r: &Row| Ok(Priority::text(&r.get::<_, String>(0)?, &r.get::<_, String>(1)?, &r.get::<_, String>(2)?));
            if let Some(text) = text.query_row(params![account, id], read).optional()? {
                found.push((account, id, text));
            }
        }
        Ok(found)
    }

    /// Choices for mail the model had not read, with the text of its newest message.
    pub fn choices_to_read(&self) -> Result<Vec<(i64, String)>> {
        let mut q = self.0.prepare_cached(
            "SELECT c.id, CASE WHEN from_name = '' THEN from_address ELSE from_name END, subject, preview, max(received_at)
             FROM priority_choice c JOIN email e ON e.account = c.account AND e.thread = c.thread WHERE c.numbers IS NULL GROUP BY c.id",
        )?;
        let rows = q.query_map([], |r| {
            let text = |n| r.get::<_, String>(n);
            Ok((r.get(0)?, Priority::text(&text(1)?, &text(2)?, &text(3)?)))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Stores what the model has read. Mail that is gone by now is left out.
    pub fn save_meanings(&mut self, mail: &[(i64, String, Vec<f32>)], choices: &[(i64, Vec<f32>)]) -> Result<()> {
        let tx = self.0.transaction()?;
        for (account, email, numbers) in mail {
            let sql = "INSERT OR REPLACE INTO meaning (account, email, numbers, priority) SELECT account, id, ?, 0 FROM email WHERE account = ? AND id = ?";
            tx.prepare_cached(sql)?.execute(params![to_blob(numbers), account, email])?;
        }
        for (id, numbers) in choices {
            tx.execute("UPDATE priority_choice SET numbers = ? WHERE id = ?", params![to_blob(numbers), id])?;
        }
        // Of what was read long ago, only the verdict is kept.
        tx.execute(
            &format!("UPDATE meaning SET numbers = x'' WHERE numbers <> x'' AND EXISTS (SELECT 1 FROM email e WHERE e.account = meaning.account AND e.id = meaning.email AND e.seen
                 AND e.received_at < (SELECT max(received_at) FROM email WHERE account = meaning.account) - {READ_DAYS} * 86400)"),
            [],
        )?;
        Ok(tx.commit()?)
    }

    pub fn priority_choices(&self) -> Result<Vec<Choice>> {
        let mut q = self.0.prepare_cached("SELECT account, priority, known, numbers FROM priority_choice WHERE numbers IS NOT NULL")?;
        let rows = q.query_map([], |r| Ok(Choice { account: r.get(0)?, priority: r.get(1)?, known: r.get(2)?, meaning: from_blob(&r.get::<_, Vec<u8>>(3)?) }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Mail the model has read, except for old mail.
    pub fn understood(&self) -> Result<Vec<Understood>> {
        let mut q = self.0.prepare_cached(&format!(
            "SELECT m.account, m.email, m.priority, {}, m.numbers FROM meaning m JOIN email e ON e.account = m.account AND e.id = m.email WHERE m.numbers <> x''", known("e"),
        ))?;
        let rows = q.query_map([], |r| {
            Ok(Understood { account: r.get(0)?, email: r.get(1)?, priority: r.get(2)?, known: r.get(3)?, meaning: from_blob(&r.get::<_, Vec<u8>>(4)?) })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_judged(&mut self, judged: &[(i64, &str, bool)]) -> Result<()> {
        let tx = self.0.transaction()?;
        for (account, email, priority) in judged {
            tx.prepare_cached("UPDATE meaning SET priority = ? WHERE account = ? AND email = ?")?.execute(params![priority, account, email])?;
        }
        Ok(tx.commit()?)
    }

    /// Forgets everything the model has read and what the user chose.
    pub fn forget_priority(&mut self) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute_batch("DELETE FROM meaning; DELETE FROM priority_choice;")?;
        Ok(tx.commit()?)
    }

    /// The groups that are kept apart from Primary.
    pub fn categories(&self) -> Result<Vec<Category>> {
        let mut q = self.0.prepare_cached("SELECT category FROM shown_category WHERE shown_as > 0 ORDER BY category")?;
        let rows = q.query_map([], |r| Ok(category(r.get(0)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn show_category(&self, category: Category, on: bool) -> Result<()> {
        let shown_as = if on { category as i64 } else { 0 };
        self.0.execute("UPDATE shown_category SET shown_as = ? WHERE category = ?", params![shown_as, category as i64])?;
        Ok(())
    }

    /// Says where mail from an address belongs, or with `None` leaves that to the other rules.
    pub fn set_rule(&self, address: &str, category: Option<Category>) -> Result<()> {
        match category {
            Some(c) => self.0.execute("INSERT OR REPLACE INTO sender_rule (address, category) VALUES (?, ?)", params![address, c as i64])?,
            None => self.0.execute("DELETE FROM sender_rule WHERE address = ?", [address])?,
        };
        Ok(())
    }

    /// `None` when the account is not sorted, when every group is off, or when nobody else wrote in the conversation.
    pub fn sorting(&self, account: i64, thread: &str) -> Result<Option<Sorting>> {
        let mut q = self.0.prepare_cached(&format!(
            "SELECT {}, from_address, (SELECT category FROM sender_rule WHERE address = from_address)
             FROM email WHERE account = ?1 AND thread = ?2 AND {IN_INBOX} AND from_address <> ''
                 AND (SELECT sorting FROM account WHERE id = ?1) AND EXISTS (SELECT 1 FROM shown_category WHERE shown_as > 0)
                 AND NOT EXISTS (SELECT 1 FROM identity i WHERE i.account = ?1 AND i.email = from_address COLLATE NOCASE)
             ORDER BY received_at DESC, id LIMIT 1",
            thread_category("email")
        ))?;
        let row = |r: &Row| {
            Ok(Sorting { category: category(r.get(0)?), sender: r.get(1)?, rule: r.get::<_, Option<i64>>(2)?.map(category) })
        };
        Ok(q.query_row(params![account, thread], row).optional()?)
    }

    /// Remembers whom the user has written to, and in which conversations.
    pub fn save_written(&mut self, account: i64, written: &[Written]) -> Result<()> {
        let tx = self.0.transaction()?;
        for w in written {
            tx.prepare_cached("INSERT OR IGNORE INTO written_in (account, thread) VALUES (?, ?)")?.execute(params![account, w.thread])?;
            for address in &w.to {
                tx.prepare_cached("INSERT OR IGNORE INTO written_to (address, account) VALUES (?, ?)")?.execute(params![address, account])?;
            }
        }
        tx.execute("UPDATE account SET sent_to_read = 0 WHERE id = ?", [account])?;
        Ok(tx.commit()?)
    }

    /// The newest messages whose group is not known yet.
    pub fn unsorted(&self, account: i64, limit: usize) -> Result<Vec<String>> {
        let mut q = self.0.prepare_cached(
            "SELECT id FROM email WHERE account = ? AND category IS NULL ORDER BY received_at DESC, id LIMIT ?",
        )?;
        let rows = q.query_map(params![account, limit as i64], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Stores what the server says about messages from [`Store::unsorted`].
    pub fn save_sorted(&mut self, account: i64, asked: &[String], emails: &[Email]) -> Result<()> {
        let tx = self.0.transaction()?;
        save_emails(&tx, account, emails)?;
        for id in asked {
            // The server no longer has it, and will say so in the next list of changes.
            let sql = "UPDATE email SET category = 0 WHERE account = ? AND id = ? AND category IS NULL";
            tx.prepare_cached(sql)?.execute(params![account, id])?;
        }
        Ok(tx.commit()?)
    }

    pub fn remove_account(&self, id: i64) -> Result<()> {
        self.0.execute("DELETE FROM account WHERE id = ?", [id])?;
        Ok(())
    }

    pub fn sync_state(&self, account: i64) -> Result<SyncState> {
        self.0
            .query_row("SELECT cursor, oldest, complete, sent_to_read FROM account WHERE id = ?", [account], |r| {
                Ok(SyncState { cursor: r.get(0)?, oldest: r.get(1)?, complete: r.get(2)?, sent_to_read: r.get(3)? })
            })
            .optional()?
            .ok_or(Error::UnknownAccount(account))
    }

    pub fn set_mailboxes(&mut self, account: i64, mailboxes: &[Mailbox]) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute("DELETE FROM mailbox WHERE account = ?", [account])?;
        for m in mailboxes {
            tx.execute(
                "INSERT INTO mailbox (account, id, name, parent, role) VALUES (?, ?, ?, ?, ?)",
                params![account, m.id, m.name, m.parent, m.role],
            )?;
        }
        Ok(tx.commit()?)
    }

    pub fn mailbox(&self, account: i64, role: Role) -> Result<Option<String>> {
        let sql = "SELECT id FROM mailbox WHERE account = ? AND role = ?";
        Ok(self.0.query_row(sql, params![account, role.as_str()], |r| r.get(0)).optional()?)
    }

    /// Stores a page of the inbox. The first page replaces whatever was there.
    pub fn save_page(&mut self, account: i64, page: &Page, first: bool, complete: bool) -> Result<()> {
        let tx = self.0.transaction()?;
        // Starting over, because the server no longer knows what changed.
        let (newest, known) = if first { (newest(&tx, account)?, fresh(&tx, account)?) } else { (None, Vec::new()) };
        if first {
            tx.execute("DELETE FROM email WHERE account = ?", [account])?;
            tx.execute("UPDATE account SET cursor = ?, oldest = NULL WHERE id = ?", params![page.cursor, account])?;
        }
        save_emails(&tx, account, &page.emails)?;
        for (email, state) in &known {
            tx.execute("UPDATE email SET fresh = ? WHERE account = ? AND id = ?", params![state, account, email])?;
        }
        if let Some(newest) = newest {
            for e in page.emails.iter().filter(|e| e.received_at > newest) {
                set_fresh(&tx, account, &e.id)?;
            }
        }
        let oldest = page.emails.iter().map(|e| e.received_at).min();
        tx.execute(
            "UPDATE account SET oldest = coalesce(?, oldest), complete = ? WHERE id = ?",
            params![oldest, complete, account],
        )?;
        Ok(tx.commit()?)
    }

    pub fn save_change(&mut self, account: i64, change: &Change) -> Result<()> {
        let tx = self.0.transaction()?;
        for id in &change.removed {
            tx.execute("DELETE FROM email WHERE account = ? AND id = ?", params![account, id])?;
            tx.execute("DELETE FROM pending WHERE account = ? AND email = ?", params![account, id])?;
        }
        // Old mail also shows up as new, for example when it is copied from another server.
        let since = newest(&tx, account)?.map_or(i64::MIN, |at| at - 24 * 60 * 60);
        let mut arrived = Vec::new();
        for e in change.changed.iter().filter(|e| e.received_at >= since) {
            let sql = "SELECT EXISTS (SELECT 1 FROM email WHERE account = ? AND id = ?)";
            if !tx.query_row(sql, params![account, e.id], |r| r.get(0))? {
                arrived.push(&e.id);
            }
        }
        save_emails(&tx, account, &change.changed)?;
        let waiting = waiting(&tx, account)?;
        for (id, seen, flagged) in &change.flags {
            let sql = "UPDATE email SET seen = ?, flagged = ? WHERE account = ? AND id = ?";
            tx.prepare_cached(sql)?.execute(params![seen, flagged, account, id])?;
            waiting.get(id).into_iter().flatten().try_for_each(|update| apply(&tx, account, id, update))?;
        }
        for email in arrived {
            set_fresh(&tx, account, email)?;
        }
        // Sent from here or from another device. Its recipients are not part of the change.
        let sent = "SELECT id FROM mailbox WHERE account = ? AND role = 'sent'";
        let sent: Option<String> = tx.query_row(sent, [account], |r| r.get(0)).optional()?;
        let sent = change.changed.iter().filter(|e| e.mailboxes.iter().any(|m| Some(m) == sent.as_ref())).count();
        let sql = "UPDATE account SET cursor = ?, sent_to_read = max(sent_to_read, ?) WHERE id = ?";
        tx.execute(sql, params![change.cursor, sent as i64, account])?;
        Ok(tx.commit()?)
    }

    /// Conversations in the inbox with new unread mail of any group, newest first.
    pub fn notices(&mut self) -> Result<Vec<Notice>> {
        let tx = self.0.transaction()?;
        let mut notices: Vec<Notice> = Vec::new();
        {
            let mut q = tx.prepare_cached(&format!(
                "SELECT account, thread, from_name, from_address, subject, preview, received_at, possible_spam, fresh,
                     {}, {}, (SELECT max(until, received_at * 1000) FROM snooze z WHERE z.account = email.account AND z.thread = email.thread)
                 FROM email WHERE fresh > 0 AND seen = 0 AND {IN_INBOX} AND NOT {} ORDER BY received_at DESC, id",
                thread_category("email"), thread_priority("email"), asleep("email")
            ))?;
            let rows = q.query_map([], |r| {
                let back: Option<i64> = r.get(11)?;
                Ok(Notice {
                    account: r.get(0)?,
                    thread: r.get(1)?,
                    from_name: r.get(2)?,
                    from_address: r.get(3)?,
                    subject: r.get(4)?,
                    preview: r.get(5)?,
                    received_at: match back {
                        Some(at) => at / 1000,
                        None => r.get(6)?,
                    },
                    possible_spam: r.get(7)?,
                    messages: 1,
                    alert: r.get::<_, i64>(8)? == 1,
                    category: category(r.get(9)?),
                    priority: r.get(10)?,
                    is_back: back.is_some(),
                })
            })?;
            for row in rows {
                let row = row?;
                match notices.iter_mut().find(|n| n.account == row.account && n.thread == row.thread) {
                    Some(n) => {
                        n.messages += 1;
                        n.alert |= row.alert;
                    }
                    None => notices.push(row),
                }
            }
        }
        tx.execute("UPDATE email SET fresh = 2 WHERE fresh = 1", [])?;
        tx.commit()?;
        Ok(notices)
    }

    /// Forgets that mail is new, in one conversation or everywhere.
    pub fn clear_notices(&self, conversation: Option<(i64, &str)>) -> Result<()> {
        match conversation {
            Some((account, thread)) => {
                self.0.execute("UPDATE email SET fresh = 0 WHERE fresh > 0 AND account = ? AND thread = ?", params![account, thread])?
            }
            None => self.0.execute("UPDATE email SET fresh = 0 WHERE fresh > 0", [])?,
        };
        Ok(())
    }

    /// Takes a conversation out of the inbox until then, or with `None` puts it back.
    pub fn snooze(&self, account: i64, thread: &str, until: Option<i64>) -> Result<()> {
        match until {
            Some(until) => self.0.execute("INSERT OR REPLACE INTO snooze (account, thread, until) VALUES (?, ?, ?)", params![account, thread, until])?,
            None => self.0.execute("DELETE FROM snooze WHERE account = ? AND thread = ?", params![account, thread])?,
        };
        Ok(())
    }

    /// Until when a conversation is snoozed.
    pub fn snoozed_until(&self, account: i64, thread: &str) -> Result<Option<i64>> {
        let sql = "SELECT until FROM snooze WHERE account = ? AND thread = ? AND asleep";
        Ok(self.0.prepare_cached(sql)?.query_row(params![account, thread], |r| r.get(0)).optional()?)
    }

    /// When the first snoozed conversation comes back.
    pub fn first_awake(&self) -> Result<Option<i64>> {
        Ok(self.0.prepare_cached("SELECT min(until) FROM snooze WHERE asleep")?.query_row([], |r| r.get(0))?)
    }

    /// Snoozed conversations that still have mail in the inbox, by the newest of it. The next to come back is first.
    pub fn snoozed(&self) -> Result<Vec<Snoozed>> {
        let mut q = self.0.prepare_cached(&format!(
            "WITH threads AS (
                 SELECT e.*, z.until,
                     row_number() OVER (PARTITION BY e.account, e.thread ORDER BY e.received_at DESC, e.id) AS position,
                     max(e.flagged) OVER t AS any_flagged,
                     max(e.has_attachment) OVER t AS any_attachment,
                     max(e.possible_spam) OVER t AS any_possible_spam,
                     min(e.seen) OVER t AS all_seen,
                     count(*) OVER t AS messages
                 FROM snooze z CROSS JOIN email e INDEXED BY email_thread ON e.account = z.account AND e.thread = z.thread
                 WHERE z.asleep AND {}
                 WINDOW t AS (PARTITION BY e.account, e.thread))
             SELECT {ROW}, all_seen, until FROM threads WHERE position = 1 ORDER BY until, account, thread",
            in_inbox("e")
        ))?;
        let rows = q.query_map([], |r| Ok(Snoozed { row: inbox_row(r)?, seen: r.get(11)?, until: r.get(12)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Brings back the conversations whose time has come: the newest message of each is unread and new again.
    /// Returns how many.
    pub fn wake(&mut self, now: i64) -> Result<usize> {
        if self.first_awake()?.is_none_or(|first| first > now) {
            return Ok(0);
        }
        let tx = self.0.transaction()?;
        let due: Vec<(i64, String)> = tx
            .prepare("SELECT account, thread FROM snooze WHERE asleep AND until <= ?")?
            .query_map([now], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        let mut woken = 0;
        for (account, thread) in due {
            tx.execute("UPDATE snooze SET asleep = 0 WHERE account = ? AND thread = ?", params![account, thread])?;
            let sql = format!("SELECT id, seen FROM email WHERE account = ? AND thread = ? AND {IN_INBOX} ORDER BY received_at DESC, id LIMIT 1");
            let newest: Option<(String, bool)> = tx.query_row(&sql, params![account, thread], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
            let Some((email, seen)) = newest else { continue }; // moved away meanwhile
            if seen {
                let unread = EmailUpdate::Seen(false);
                apply(&tx, account, &email, &unread)?;
                tx.execute("INSERT INTO pending (account, email, action) VALUES (?, ?, ?)", params![account, email, json(&unread)])?;
            }
            tx.execute("UPDATE email SET fresh = 1 WHERE account = ? AND id = ?", params![account, email])?;
            woken += 1;
        }
        // Those that were read since they came back are like any other mail.
        tx.execute(
            &format!("DELETE FROM snooze WHERE NOT asleep AND NOT EXISTS (
                 SELECT 1 FROM email WHERE account = snooze.account AND thread = snooze.thread AND seen = 0 AND {IN_INBOX})"),
            [],
        )?;
        tx.commit()?;
        Ok(woken)
    }

    pub fn save_emails(&mut self, account: i64, emails: &[Email]) -> Result<()> {
        let tx = self.0.transaction()?;
        save_emails(&tx, account, emails)?;
        Ok(tx.commit()?)
    }

    /// Messages in `gone` are no longer on the server.
    pub fn save_conversation(&mut self, account: i64, messages: &[(Email, Body)], gone: &[String]) -> Result<()> {
        let tx = self.0.transaction()?;
        for id in gone {
            tx.execute("DELETE FROM email WHERE account = ? AND id = ?", params![account, id])?;
        }
        for (email, body) in messages {
            save_emails(&tx, account, std::slice::from_ref(email))?;
            tx.execute(
                "INSERT OR REPLACE INTO body (account, email, text, html, envelope) VALUES (?, ?, ?, ?, ?)",
                params![account, email.id, body.text, body.html, json(&body.envelope)],
            )?;
        }
        Ok(tx.commit()?)
    }

    /// Oldest first. Leaves out drafts. Spam and deleted messages are only shown on their own, as `only`.
    pub fn conversation(&self, account: i64, thread: &str, only: Option<Role>) -> Result<Vec<Message>> {
        let mut q = self.0.prepare_cached(
            "SELECT e.id, e.from_name, e.from_address, e.subject, e.preview, e.received_at, e.seen, e.flagged,
                    b.email IS NOT NULL, b.text, b.html, b.envelope, e.possible_spam, e.has_attachment
             FROM email e LEFT JOIN body b ON b.account = e.account AND b.email = e.id
             WHERE e.account = ?1 AND e.thread = ?2 AND (?3 IS NOT NULL) = EXISTS (
                 SELECT 1 FROM email_mailbox em JOIN mailbox m ON m.account = em.account AND m.id = em.mailbox
                 WHERE em.account = e.account AND em.email = e.id
                     AND (m.role = ?3 OR (?3 IS NULL AND m.role IN ('junk', 'trash', 'drafts'))))
             ORDER BY e.received_at, e.id",
        )?;
        let rows = q.query_map(params![account, thread, only.map(Role::as_str)], |r| {
            let body = if r.get(8)? { Some(Body { text: r.get(9)?, html: r.get(10)?, envelope: from_json(r, 11)?.unwrap_or_default() }) } else { None };
            Ok(Message {
                id: r.get(0)?,
                from_name: r.get(1)?,
                from_address: r.get(2)?,
                subject: r.get(3)?,
                preview: r.get(4)?,
                received_at: r.get(5)?,
                seen: r.get(6)?,
                flagged: r.get(7)?,
                possible_spam: r.get(12)?,
                has_attachment: r.get(13)?,
                body,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn known(&self, account: i64) -> Result<Vec<Known>> {
        let mut q = self.0.prepare_cached("SELECT id, seen, flagged FROM email WHERE account = ?")?;
        let rows = q.query_map([account], |r| Ok(Known { id: r.get(0)?, seen: r.get(1)?, flagged: r.get(2)?, mailboxes: Vec::new() }))?;
        let mut known: Vec<Known> = rows.collect::<rusqlite::Result<_>>()?;
        let mut boxes: HashMap<String, Vec<String>> = HashMap::new();
        let mut q = self.0.prepare_cached("SELECT email, mailbox FROM email_mailbox WHERE account = ?")?;
        let mut rows = q.query([account])?;
        while let Some(r) = rows.next()? {
            boxes.entry(r.get(0)?).or_default().push(r.get(1)?);
        }
        known.iter_mut().for_each(|k| k.mailboxes = boxes.remove(&k.id).unwrap_or_default());
        Ok(known)
    }

    pub fn ids_in(&self, account: i64, thread: &str) -> Result<Vec<String>> {
        let mut q = self.0.prepare_cached("SELECT id FROM email WHERE account = ? AND thread = ?")?;
        let rows = q.query_map(params![account, thread], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Follows a message whose id changed on the server.
    pub fn rename_email(&mut self, account: i64, old: &str, new: &str) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.pragma_update(None, "defer_foreign_keys", true)?;
        let sql = "SELECT EXISTS (SELECT 1 FROM email WHERE account = ? AND id = ?)";
        if tx.query_row(sql, params![account, old], |r| r.get(0))? {
            tx.execute("DELETE FROM email WHERE account = ? AND id = ?", params![account, new])?;
            tx.execute("UPDATE email SET id = ? WHERE account = ? AND id = ?", params![new, account, old])?;
        }
        for table in ["body", "email_mailbox", "pending", "meaning"] {
            tx.execute(&format!("UPDATE {table} SET email = ? WHERE account = ? AND email = ?"), params![new, account, old])?;
        }
        tx.execute(
            "UPDATE draft SET source = json_set(source, '$.email', ?1)
             WHERE json_extract(source, '$.account') = ?2 AND json_extract(source, '$.email') = ?3",
            params![new, account, old],
        )?;
        Ok(tx.commit()?)
    }

    pub fn remove_email(&self, account: i64, email: &str) -> Result<()> {
        self.0.execute("DELETE FROM email WHERE account = ? AND id = ?", params![account, email])?;
        Ok(())
    }

    /// Applies updates locally and queues them for the server.
    pub fn enqueue(&mut self, account: i64, updates: &[(String, EmailUpdate)]) -> Result<()> {
        self.enqueue_all(updates.iter().map(|(email, update)| (account, email.as_str(), update)))
    }

    /// The same for several accounts. All at once, because every commit waits for the disk.
    pub fn enqueue_all<'a>(&mut self, updates: impl IntoIterator<Item = (i64, &'a str, &'a EmailUpdate)>) -> Result<()> {
        let tx = self.0.transaction()?;
        for (account, email, update) in updates {
            apply(&tx, account, email, update)?;
            tx.prepare_cached("INSERT INTO pending (account, email, action) VALUES (?, ?, ?)")?.execute(params![account, email, json(update)])?;
        }
        Ok(tx.commit()?)
    }

    pub fn pending(&self, account: i64) -> Result<Vec<Pending>> {
        pending(&self.0, account)
    }

    pub fn finish(&mut self, pending: &[i64]) -> Result<()> {
        let tx = self.0.transaction()?;
        for id in pending {
            tx.prepare_cached("DELETE FROM pending WHERE id = ?")?.execute([id])?;
        }
        Ok(tx.commit()?)
    }

    /// What is new in a conversation, wherever it is.
    pub fn unread_in(&self, account: i64, thread: &str) -> Result<Vec<String>> {
        let mut q = self.0.prepare_cached(&format!(
            "SELECT e.id FROM email e INDEXED BY email_thread WHERE e.account = ? AND e.thread = ? AND e.seen = 0 AND NOT {HIDDEN}"
        ))?;
        let rows = q.query_map(params![account, thread], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Goes through all mail, at most `limit` conversations of each account. The words are in lower case.
    /// Mail in `found` fits whatever it says. `names` is what the user calls people, by address in lower case.
    pub fn search(&self, query: &Query, attached: bool, found: &HashMap<i64, Vec<String>>, names: &HashMap<String, String>, limit: u32) -> Result<Vec<Found>> {
        let mut mail = self.0.prepare_cached(
            "SELECT e.id, e.thread, e.from_name, e.from_address, e.subject, e.preview, b.text, e.received_at, e.has_attachment
             FROM email e INDEXED BY email_time LEFT JOIN body b ON b.account = e.account AND b.email = e.id
             WHERE e.account = ? ORDER BY e.received_at DESC, e.id",
        )?;
        let mut hidden = self.0.prepare_cached(&format!("SELECT {HIDDEN} FROM email e WHERE e.account = ? AND e.id = ?"))?;
        let mut thread = self.0.prepare_cached(&format!(
            "SELECT max(e.flagged), max(e.has_attachment), count(*), max(e.possible_spam), min(e.seen)
             FROM email e INDEXED BY email_thread WHERE e.account = ? AND e.thread = ? AND NOT {HIDDEN}"
        ))?;
        let mut all = Vec::new();
        for account in self.accounts()?.into_iter().map(|a| a.id) {
            let found: HashSet<&str> = found.get(&account).into_iter().flatten().map(String::as_str).collect();
            let mut threads = HashSet::new();
            let mut rows = mail.query([account])?;
            while let Some(r) = rows.next()? {
                let text = |n: usize| r.get_ref(n).ok().and_then(|v| v.as_str().ok()).unwrap_or_default();
                let has_attachment: bool = r.get(8)?;
                let fits = || {
                    if attached && !has_attachment {
                        return false;
                    }
                    let mut texts: Vec<String> = (2..7).map(|n| text(n).to_lowercase()).collect();
                    texts.extend(names.get(&texts[1]).map(|name| name.to_lowercase()));
                    let has = |texts: &[&String], w: &String| texts.iter().any(|t| t.contains(w));
                    let all: Vec<&String> = texts.iter().collect();
                    let sender: Vec<&String> = texts[..2].iter().chain(texts.get(5)).collect();
                    query.words.iter().all(|w| has(&all, w)) && query.from.iter().all(|w| has(&sender, w))
                };
                if threads.contains(text(1)) || !(found.contains(text(0)) || fits()) || hidden.query_row(params![account, text(0)], |r| r.get(0))? {
                    continue;
                }
                let found = thread.query_row(params![account, text(1)], |t| {
                    Ok(Found {
                        row: InboxRow {
                            account,
                            thread: r.get(1)?,
                            from_name: r.get(2)?,
                            from_address: r.get(3)?,
                            subject: r.get(4)?,
                            preview: r.get(5)?,
                            received_at: r.get(7)?,
                            flagged: t.get(0)?,
                            has_attachment: t.get(1)?,
                            messages: t.get(2)?,
                            possible_spam: t.get(3)?,
                        },
                        seen: t.get(4)?,
                    })
                })?;
                threads.insert(found.row.thread.clone());
                all.push(found);
                if threads.len() == limit as usize {
                    break;
                }
            }
        }
        all.sort_by_key(|f| std::cmp::Reverse(f.row.received_at));
        Ok(all)
    }

    /// Stores mail that is not here yet or that is in `update`, and leaves the rest as it is.
    pub fn add_emails(&mut self, account: i64, emails: &[Email], update: &[String]) -> Result<()> {
        let tx = self.0.transaction()?;
        for e in emails {
            let known = !update.contains(&e.id) && tx.prepare_cached("SELECT 1 FROM email WHERE account = ? AND id = ?")?.exists(params![account, e.id])?;
            if !known {
                save_emails(&tx, account, std::slice::from_ref(e))?;
            }
        }
        Ok(tx.commit()?)
    }

    /// Messages of a conversation that are in one mailbox.
    pub fn thread_in(&self, role: Role, account: i64, thread: &str) -> Result<Vec<InThread>> {
        let mut q = self.0.prepare_cached(
            // Left to choose, SQLite goes through the whole mailbox each time.
            "SELECT e.id, e.seen FROM email e INDEXED BY email_thread
             CROSS JOIN email_mailbox em ON em.account = e.account AND em.email = e.id
             CROSS JOIN mailbox m ON m.account = em.account AND m.id = em.mailbox AND m.role = ?
             WHERE e.account = ? AND e.thread = ?",
        )?;
        let emails: Vec<(String, bool)> =
            q.query_map(params![role.as_str(), account, thread], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        let mut q = self.0.prepare_cached("SELECT mailbox FROM email_mailbox WHERE account = ? AND email = ?")?;
        emails
            .into_iter()
            .map(|(id, seen)| {
                let mailboxes = q.query_map(params![account, id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
                Ok((id, seen, mailboxes))
            })
            .collect()
    }

    /// Messages of a conversation that are in this mailbox.
    pub fn thread_at(&self, account: i64, thread: &str, mailbox: &str) -> Result<Vec<InThread>> {
        let mut q = self.0.prepare_cached(
            "SELECT e.id, e.seen, (SELECT json_group_array(mailbox) FROM email_mailbox WHERE account = e.account AND email = e.id)
             FROM email e INDEXED BY email_thread WHERE e.account = ?1 AND e.thread = ?2
                 AND EXISTS (SELECT 1 FROM email_mailbox em WHERE em.account = ?1 AND em.email = e.id AND em.mailbox = ?3)",
        )?;
        let rows = q.query_map(params![account, thread, mailbox], |r| Ok((r.get(0)?, r.get(1)?, from_json(r, 2)?.unwrap_or_default())))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Every message that a conversation shows, wherever it is, except those from the addresses in `without`.
    pub fn thread_shown(&self, account: i64, thread: &str, without: &[String]) -> Result<Vec<InThread>> {
        let mut q = self.0.prepare_cached(&format!(
            "SELECT e.id, e.seen, (SELECT json_group_array(mailbox) FROM email_mailbox WHERE account = e.account AND email = e.id)
             FROM email e INDEXED BY email_thread WHERE e.account = ? AND e.thread = ? AND NOT {HIDDEN}
                 AND lower(e.from_address) NOT IN (SELECT lower(value) FROM json_each(?))"
        ))?;
        let rows = q.query_map(params![account, thread, json(&without)], |r| Ok((r.get(0)?, r.get(1)?, from_json(r, 2)?.unwrap_or_default())))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Conversations in the inboxes of these accounts, or in the unified inbox when there are none.
    ///
    /// While older mail is still loading, the unified inbox stops at the point every
    /// account has reached. Otherwise gaps would fill in above mail already on screen.
    pub fn inbox(&self, accounts: &[i64], section: Section, offset: u32, limit: u32) -> Result<Vec<InboxRow>> {
        let half = match section {
            Section::Seen => Some(None),
            Section::SeenPriority => Some(Some(true)),
            Section::SeenOther => Some(Some(false)),
            _ => None,
        };
        if let Some(half) = half {
            return self.seen(accounts, half, offset as usize, limit as usize);
        }
        let new = self.new_mail(accounts)?.into_iter().filter(|n| n.is_in(section));
        Ok(new.skip(offset as usize).take(limit as usize).map(|n| n.row).collect())
    }

    /// How many messages each account has here, without names, and how large the database is.
    pub fn sizes(&self) -> Result<String> {
        let mut q = self.0.prepare("SELECT account, count(*), sum(NOT seen) FROM email GROUP BY account")?;
        let rows = q.query_map([], |r| Ok(format!("account {}: {} messages, {} unread\n", r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?;
        let accounts: String = rows.collect::<rusqlite::Result<_>>()?;
        let bytes: i64 = self.0.query_row("SELECT page_count * page_size FROM pragma_page_count, pragma_page_size", [], |r| r.get(0))?;
        Ok(format!("{accounts}database: {} MB\n", bytes / 1_000_000))
    }

    /// Every conversation with new mail, newest first.
    pub fn new_mail(&self, accounts: &[i64]) -> Result<Vec<NewMail>> {
        let sql = format!(
            "{}, heads AS (SELECT * FROM threads WHERE position = 1)
             SELECT h.account, h.thread, from_name, from_address, subject, preview,
                 max(h.received_at, coalesce((SELECT until / 1000 FROM snooze z WHERE z.account = h.account AND z.thread = h.thread), 0)) AS shown_at,
                 h.any_flagged, h.any_attachment, h.messages, h.any_possible_spam, h.thread_category, coalesce({}, 0)
             FROM heads h CROSS JOIN email e ON e.account = h.account AND e.id = h.id ORDER BY shown_at DESC, h.account, h.id",
            new_threads(), thread_priority("h")
        );
        let mut q = self.0.prepare_cached(&sql)?;
        let rows = q.query_map(params![json(&accounts), true], |r| Ok(NewMail { row: inbox_row(r)?, category: category(r.get(11)?), priority: r.get(12)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// How many conversations with new mail each of these accounts has, by group and by priority.
    /// With `together`, they are counted as they appear in one list.
    pub fn new_counts(&self, accounts: &[i64], together: bool) -> Result<Vec<NewCount>> {
        let sql = format!(
            "{} SELECT account, thread_category, coalesce({}, 0) AS matters, count(*) FROM threads WHERE position = 1 GROUP BY 1, 2, 3",
            new_threads(), thread_priority("threads")
        );
        let mut q = self.0.prepare_cached(&sql)?;
        let rows = q.query_map(params![json(&accounts), together], |r| {
            Ok(NewCount { account: r.get(0)?, category: category(r.get(1)?), priority: r.get(2)?, count: r.get(3)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn seen(&self, accounts: &[i64], half: Option<bool>, offset: usize, limit: usize) -> Result<Vec<InboxRow>> {
        let of_thread = |what: &str| format!(
            "(SELECT {what} FROM email t INDEXED BY email_thread WHERE t.account = h.account AND t.thread = h.thread AND t.received_at >= ?2 AND {})",
            in_inbox("t")
        );
        let columns = format!(
            "h.account, h.thread, h.from_name, h.from_address, h.subject, h.preview, h.received_at, {}, {}, {}, {}, h.id",
            of_thread("max(t.flagged)"), of_thread("max(t.has_attachment)"), of_thread("count(*)"), of_thread("max(t.possible_spam)")
        );
        let enough = offset.saturating_add(limit).min(i64::MAX as usize) as i64;
        let mut found = self.seen_heads(accounts, half, &columns, enough, |r| Ok((inbox_row(r)?, r.get::<_, String>(11)?)))?;
        found.sort_by(|(a, x), (b, y)| b.received_at.cmp(&a.received_at).then(a.account.cmp(&b.account)).then_with(|| x.cmp(y)));
        Ok(found.into_iter().skip(offset).take(limit).map(|(row, _)| row).collect())
    }

    /// When each conversation that has been read was received, newest first. `half` is the part that matters, or the rest.
    pub fn seen_times(&self, accounts: &[i64], half: Option<bool>) -> Result<Vec<i64>> {
        let mut times: Vec<i64> = self.seen_heads(accounts, half, "h.received_at", i64::MAX, |r| r.get(0))?;
        times.sort_by_key(|t| std::cmp::Reverse(*t));
        Ok(times)
    }

    /// These columns of the newest message of each conversation that has been read, by account. Goes from the newest
    /// message back, and stops as soon as it has enough.
    fn seen_heads<T>(&self, accounts: &[i64], half: Option<bool>, columns: &str, enough: i64, read: impl Fn(&rusqlite::Row) -> rusqlite::Result<T>) -> Result<Vec<T>> {
        let mut q = self.0.prepare_cached(&format!("{SHOWN} SELECT id, cut, (SELECT priority FROM account a WHERE a.id = shown.id) FROM shown"))?;
        let shown = q.query_map(params![json(&accounts), true], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        let shown: Vec<(i64, i64, bool)> = shown.collect::<rusqlite::Result<_>>()?;
        let is_head = format!(
            "h.received_at >= ?2 AND h.seen = 1 AND {} AND NOT {} AND NOT EXISTS (
                 SELECT 1 FROM email n INDEXED BY email_thread WHERE n.account = h.account AND n.thread = h.thread AND n.received_at >= ?2
                 AND (n.seen = 0 OR n.received_at > h.received_at OR n.received_at = h.received_at AND n.id < h.id) AND {})
             AND (?4 IS NULL OR (CASE WHEN {} = 0 THEN coalesce({}, 0) ELSE 0 END) = ?4)
             ORDER BY h.received_at DESC, h.id LIMIT ?3",
            in_inbox("h"), asleep("h"), in_inbox("n"), thread_category("h"), thread_priority("h")
        );
        let all = format!("SELECT {columns} FROM email h INDEXED BY email_time WHERE h.account = ?1 AND {is_head}");
        // Little may matter among much, so this does not go through all of it.
        let few = format!(
            "WITH wanted AS MATERIALIZED (
                 SELECT w.thread FROM meaning x INDEXED BY meaning_matters CROSS JOIN email w ON w.account = x.account AND w.id = x.email
                 WHERE x.account = ?1 AND x.priority = 1
                 UNION SELECT thread FROM priority_choice WHERE account = ?1 AND priority = 1)
             SELECT {columns} FROM wanted CROSS JOIN email h INDEXED BY email_thread ON h.account = ?1 AND h.thread = wanted.thread WHERE {is_head}"
        );
        let mut found = Vec::new();
        for (account, cut, sorted) in shown {
            let mut q = self.0.prepare_cached(if half == Some(true) && sorted { &few } else { &all })?;
            let rows = q.query_map(params![account, cut, enough, half], &read)?;
            found.extend(rows.collect::<rusqlite::Result<Vec<T>>>()?);
        }
        Ok(found)
    }

    /// Every mailbox of every account.
    pub fn mailboxes(&self) -> Result<Vec<(i64, Mailbox)>> {
        let mut q = self.0.prepare_cached("SELECT account, id, name, parent, role FROM mailbox")?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, Mailbox { id: r.get(1)?, name: r.get(2)?, parent: r.get(3)?, role: r.get(4)? })))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Conversations with mail in one of these mailboxes received at `since` or later, described by the newest of it.
    /// Those of Sent say whom the mail went to instead of who wrote it. What Archive shows is in none of the other
    /// places with a purpose, because Gmail keeps all mail there.
    pub fn folder(&self, mailboxes: &[(i64, String)], role: Option<Role>, since: i64, limit: u32) -> Result<Vec<Found>> {
        let mut q = self.0.prepare_cached(&format!(
            "WITH threads AS (
                 SELECT e.*,
                     row_number() OVER (PARTITION BY e.account, e.thread ORDER BY e.received_at DESC, e.id) AS position,
                     max(e.flagged) OVER t AS any_flagged,
                     max(e.has_attachment) OVER t AS any_attachment,
                     max(e.possible_spam) OVER t AS any_possible_spam,
                     min(e.seen) OVER t AS all_seen,
                     count(*) OVER t AS messages
                 FROM json_each(?1) f
                 CROSS JOIN email_mailbox em ON em.account = f.value ->> 0 AND em.mailbox = f.value ->> 1
                 CROSS JOIN email e ON e.account = em.account AND e.id = em.email
                 WHERE e.received_at >= ?2 AND NOT (?3 AND EXISTS (
                     SELECT 1 FROM email_mailbox o CROSS JOIN mailbox m ON m.account = o.account AND m.id = o.mailbox
                     WHERE o.account = e.account AND o.email = e.id AND m.role IN ('inbox', 'sent', 'drafts', 'junk', 'trash')))
                 WINDOW t AS (PARTITION BY e.account, e.thread))
             SELECT {ROW}, all_seen, recipients FROM threads WHERE position = 1 ORDER BY received_at DESC, account, id LIMIT ?4"
        ))?;
        let rows = q.query_map(params![json(&mailboxes), since, role == Some(Role::Archive), limit], |r| {
            let (mut row, seen) = (inbox_row(r)?, r.get(11)?);
            let to: Vec<Address> = from_json(r, 12)?.unwrap_or_default();
            if role == Some(Role::Sent) && !to.is_empty() {
                let name = |a: &Address| if a.name.is_empty() { a.email.clone() } else { a.name.clone() };
                row.from_name = to.iter().map(name).collect::<Vec<_>>().join(", ");
                // With several, a picture of the first would be misleading.
                row.from_address = if let [only] = &to[..] { only.email.clone() } else { String::new() };
            }
            Ok(Found { row, seen })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Mail in this mailbox received after `after` and up to `until`.
    pub fn ids_between(&self, account: i64, mailbox: &str, after: Option<i64>, until: Option<i64>) -> Result<Vec<String>> {
        let mut q = self.0.prepare_cached(
            "SELECT e.id FROM email_mailbox em CROSS JOIN email e ON e.account = em.account AND e.id = em.email
             WHERE em.account = ?1 AND em.mailbox = ?2 AND (?3 IS NULL OR e.received_at > ?3) AND (?4 IS NULL OR e.received_at <= ?4)",
        )?;
        let rows = q.query_map(params![account, mailbox, after, until], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_identities(&mut self, account: i64, identities: &[Identity]) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute("DELETE FROM identity WHERE account = ?", [account])?;
        for i in identities {
            let sql = "INSERT INTO identity (account, id, name, email) VALUES (?, ?, ?, ?)";
            tx.execute(sql, params![account, i.id, i.name, i.email])?;
        }
        Ok(tx.commit()?)
    }

    pub fn identities(&self) -> Result<Vec<Sender>> {
        let mut q = self.0.prepare_cached("SELECT account, id, name, email FROM identity ORDER BY account, id")?;
        let rows = q.query_map([], |r| {
            Ok(Sender { account: r.get(0)?, identity: r.get(1)?, name: r.get(2)?, email: r.get(3)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// With a `layout`, the quote is sent as this HTML.
    pub fn add_draft(&self, d: &Draft, layout: &str, source: Option<&Source>, now: i64) -> Result<i64> {
        self.0.execute(
            "INSERT INTO draft (account, identity, recipients, cc, bcc, subject, body, quote_intro, quote, source, updated_at, forwarded, styles, quote_html, revision, message_id)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, lower(hex(randomblob(16))))",
            params![d.account, d.identity, d.to, d.cc, d.bcc, d.subject, d.body, d.quote_intro, d.quote, source.map(json), now, d.forwarded, json(&d.styles), layout],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    /// Does nothing once the draft is waiting to be sent.
    pub fn save_draft(&mut self, d: &Draft, now: i64) -> Result<()> {
        let tx = self.0.transaction()?;
        // With another sender, it moves to the server of that account.
        let moves = "id = ? AND account IS NOT ? AND send_at IS NULL";
        tx.execute(&format!("INSERT OR IGNORE INTO draft_gone SELECT account, remote FROM draft WHERE {moves} AND remote IS NOT NULL"), params![d.id, d.account])?;
        tx.execute(&format!("UPDATE draft SET remote = NULL, storing = 0 WHERE {moves}"), params![d.id, d.account])?;
        tx.execute(
            "UPDATE draft SET account = ?1, identity = ?2, recipients = ?3, cc = ?4, bcc = ?5, subject = ?6, body = ?7,
                 quote_intro = ?8, quote = ?9, updated_at = ?10, revision = revision + 1, styles = ?12,
                 quote_html = iif(?8 = '' AND ?9 = '', '', quote_html)
             WHERE id = ?11 AND send_at IS NULL
                 AND (account, identity, recipients, cc, bcc, subject, body, quote_intro, quote, styles) IS NOT (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?12)",
            params![d.account, d.identity, d.to, d.cc, d.bcc, d.subject, d.body, d.quote_intro, d.quote, now, d.id, json(&tidy(&d.body, &d.styles))],
        )?;
        Ok(tx.commit()?)
    }

    /// Removes it on the server too, at the next chance.
    pub fn remove_draft(&mut self, id: i64) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute("INSERT OR IGNORE INTO draft_gone SELECT account, remote FROM draft WHERE id = ? AND remote IS NOT NULL", [id])?;
        tx.execute("DELETE FROM draft WHERE id = ?", [id])?;
        Ok(tx.commit()?)
    }

    /// The server no longer has it.
    pub fn forget_draft(&self, id: i64) -> Result<()> {
        self.0.execute("DELETE FROM draft WHERE id = ?", [id])?;
        Ok(())
    }

    /// The version it was based on is gone, but it says something else by now, so it becomes a draft of its own.
    pub fn part_draft(&self, id: i64) -> Result<()> {
        self.0.execute("UPDATE draft SET remote = NULL, storing = 0, message_id = lower(hex(randomblob(16))) WHERE id = ?", [id])?;
        Ok(())
    }

    /// Notes that this revision goes to the server now.
    pub fn storing_draft(&self, id: i64) -> Result<()> {
        self.0.execute("UPDATE draft SET storing = 1 WHERE id = ?", [id])?;
        Ok(())
    }

    /// The server would not take this revision. There is no use in trying before it changes.
    pub fn refused_draft(&self, id: i64, revision: i64) -> Result<()> {
        self.0.execute("UPDATE draft SET stored = ? WHERE id = ?", params![revision, id])?;
        Ok(())
    }

    /// The server has a draft as `remote` now, in place of the version before. With a `revision` it is that one.
    pub fn stored_draft(&mut self, account: i64, id: i64, remote: &str, revision: Option<i64>) -> Result<()> {
        let tx = self.0.transaction()?;
        let here = "id = ?1 AND account = ?2 AND remote IS NOT ?3";
        tx.execute(&format!("INSERT OR IGNORE INTO draft_gone SELECT account, remote FROM draft WHERE {here} AND remote IS NOT NULL"), params![id, account, remote])?;
        let sql = format!("UPDATE draft SET remote = ?3, storing = 0, stored = coalesce(?4, stored), formatted = formatted AND ?4 IS NULL WHERE {here}");
        if tx.execute(&sql, params![id, account, remote, revision])? == 0 {
            // It was discarded meanwhile, or got a sender in another account.
            tx.execute("INSERT OR IGNORE INTO draft_gone VALUES (?, ?)", params![account, remote])?;
        }
        Ok(tx.commit()?)
    }

    /// Adds a draft that another program left on the server, unless it is here.
    pub fn import_draft(&mut self, d: &Draft, layout: &str, source: Option<&Source>, remote: &str, files: &[OutgoingFile]) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute(
            "INSERT INTO draft (account, identity, recipients, cc, bcc, subject, body, quote_intro, quote, source, updated_at, formatted, remote, stored, styles, quote_html, forwarded, message_id)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, '', ?12, ?8, ?9, ?10, ?11, 1, ?13, ?14, ?15, lower(hex(randomblob(16)))
             WHERE NOT EXISTS (SELECT 1 FROM draft WHERE account = ?1 AND remote = ?11)",
            params![d.account, d.identity, d.to, d.cc, d.bcc, d.subject, d.body, source.map(json), d.updated_at, d.formatted, remote, d.quote, json(&d.styles), layout, d.forwarded],
        )?;
        if tx.changes() > 0 {
            let id = tx.last_insert_rowid();
            for f in files {
                let sql = "INSERT INTO draft_file (draft, name, kind, size, data) VALUES (?, ?, ?, ?, ?)";
                tx.execute(sql, params![id, f.name, f.kind, f.data.len() as i64, f.data])?;
            }
        }
        Ok(tx.commit()?)
    }

    /// Drafts to delete on the server of this account.
    pub fn gone_drafts(&self, account: i64) -> Result<Vec<String>> {
        let mut q = self.0.prepare_cached("SELECT remote FROM draft_gone WHERE account = ?")?;
        Ok(q.query_map([account], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn accounts_with_gone_drafts(&self) -> Result<Vec<i64>> {
        let mut q = self.0.prepare_cached("SELECT DISTINCT account FROM draft_gone")?;
        Ok(q.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn forget_gone_drafts(&mut self, account: i64, gone: &[String]) -> Result<()> {
        let tx = self.0.transaction()?;
        for remote in gone {
            tx.execute("DELETE FROM draft_gone WHERE account = ? AND remote = ?", params![account, remote])?;
        }
        Ok(tx.commit()?)
    }

    pub fn queue_draft(&self, id: i64, send_at: i64) -> Result<()> {
        self.0.execute("UPDATE draft SET send_at = ?, error = NULL WHERE id = ?", params![send_at, id])?;
        Ok(())
    }

    /// Changes when a waiting message goes out. False when it no longer waits, or may be on its way.
    pub fn reschedule_draft(&self, id: i64, send_at: i64) -> Result<bool> {
        let sql = "UPDATE draft SET send_at = ? WHERE id = ? AND send_at IS NOT NULL AND tried = 0";
        Ok(self.0.execute(sql, params![send_at, id])? == 1)
    }

    /// Back to writing. It gets a new message id, because it may now say something else.
    pub fn reopen_draft(&self, id: i64, error: Option<&str>) -> Result<()> {
        self.0.execute(
            "UPDATE draft SET send_at = NULL, tried = 0, message_id = lower(hex(randomblob(16))), error = ? WHERE id = ?",
            params![error, id],
        )?;
        Ok(())
    }

    /// Notes that sending begins. False when the user took the message back just before.
    pub fn begin_sending(&self, w: &Waiting) -> Result<bool> {
        let sql = "UPDATE draft SET tried = 1 WHERE id = ? AND message_id = ? AND send_at IS NOT NULL";
        Ok(self.0.execute(sql, params![w.draft.id, w.message_id])? == 1)
    }

    /// The quote of a draft with its layout. Empty if it has none.
    pub fn quote_html(&self, id: i64) -> Result<String> {
        Ok(self.0.query_row("SELECT quote_html FROM draft WHERE id = ?", [id], |r| r.get(0))?)
    }

    /// Makes a draft the answer to an invitation.
    pub fn answer_invitation(&mut self, d: &Draft, event: &Event, answer: Answer, calendar: &str, now: i64) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute("UPDATE draft SET calendar = ? WHERE id = ?", params![calendar, d.id])?;
        // Ids are used again.
        tx.execute("UPDATE invitation SET draft = NULL WHERE draft = ?", [d.id])?;
        tx.execute(
            "INSERT OR REPLACE INTO invitation (account, uid, occurrence, sequence, answer, answered_at, draft) VALUES (?, ?, ?, ?, ?, ?, ?)",
            params![d.account, event.uid, event.occurrence, event.sequence, answer.as_str(), now, d.id],
        )?;
        Ok(tx.commit()?)
    }

    /// An answer that is not sent was not given.
    pub fn withdraw_answer(&self, draft: i64) -> Result<()> {
        self.0.execute("DELETE FROM invitation WHERE draft = ?1 AND EXISTS (SELECT 1 FROM draft WHERE id = ?1 AND calendar IS NOT NULL)", [draft])?;
        Ok(())
    }

    /// What the user answered here, and when.
    pub fn invitation_answer(&self, account: i64, event: &Event) -> Result<Option<(Answer, i64)>> {
        let mut q = self.0.prepare_cached("SELECT answer, answered_at FROM invitation WHERE account = ? AND uid = ? AND occurrence = ? AND sequence = ?")?;
        let found: Option<(String, i64)> = q.query_row(params![account, event.uid, event.occurrence, event.sequence], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        Ok(found.and_then(|(answer, at)| Some((Answer::parse(&answer)?, at))))
    }

    /// The calendar file that came with a message, if it is here.
    pub fn calendar_in(&self, account: i64, email: &str) -> Result<Option<String>> {
        let mut q = self.0.prepare_cached("SELECT envelope FROM body WHERE account = ? AND email = ?")?;
        let envelope = q.query_row(params![account, email], |r| from_json::<Envelope>(r, 0)).optional()?;
        Ok(envelope.flatten().and_then(|e| e.calendar))
    }

    /// The calendar files in mail that is here.
    pub fn calendars(&self, account: i64) -> Result<Vec<CalendarMail>> {
        let mut q = self.0.prepare_cached(
            "SELECT e.id, e.from_address, e.received_at, json_extract(b.envelope, '$.calendar') FROM body b JOIN email e ON e.account = b.account AND e.id = b.email
             WHERE b.account = ? AND json_extract(b.envelope, '$.calendar') IS NOT NULL",
        )?;
        let rows = q.query_map([account], |r| Ok(CalendarMail { id: r.get(0)?, from: r.get(1)?, received_at: r.get(2)?, calendar: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn calendar(&self, draft: i64) -> Result<Option<String>> {
        Ok(self.0.query_row("SELECT calendar FROM draft WHERE id = ?", [draft], |r| r.get(0))?)
    }

    /// Drafts of all accounts, newest first, with what sending needs.
    pub fn drafts(&self) -> Result<Vec<(Waiting, Option<i64>)>> {
        let mut q = self.0.prepare_cached(
            "SELECT id, account, identity, recipients, cc, bcc, subject, body, quote_intro, quote, updated_at, send_at, error,
                 message_id, tried, source, forwarded, remote, revision, stored, storing, formatted, styles, quote_html <> '' FROM draft ORDER BY updated_at DESC, id DESC",
        )?;
        let rows = q.query_map([], |r| {
            let send_at: Option<i64> = r.get(11)?;
            let remote: Option<String> = r.get(17)?;
            let draft = Draft {
                id: r.get(0)?,
                account: r.get(1)?,
                identity: r.get(2)?,
                to: r.get(3)?,
                cc: r.get(4)?,
                bcc: r.get(5)?,
                subject: r.get(6)?,
                body: r.get(7)?,
                quote_intro: r.get(8)?,
                styles: from_json(r, 22)?.unwrap_or_default(),
                quote: r.get(9)?,
                quote_formatted: r.get(23)?,
                forwarded: r.get(16)?,
                files: Vec::new(),
                on_server: remote.is_some(),
                formatted: r.get(21)?,
                updated_at: r.get(10)?,
                state: if send_at.is_some() { DraftState::Waiting } else { DraftState::Writing },
                send_at,
                error: r.get(12)?,
            };
            let waiting = Waiting {
                draft,
                message_id: r.get(13)?,
                tried: r.get(14)?,
                source: from_json(r, 15)?,
                remote,
                revision: r.get(18)?,
                stored: r.get(19)?,
                storing: r.get(20)?,
            };
            Ok((waiting, send_at))
        })?;
        let mut drafts: Vec<(Waiting, Option<i64>)> = rows.collect::<rusqlite::Result<_>>()?;
        let mut q = self.0.prepare_cached("SELECT id, name, kind, size FROM draft_file WHERE draft = ? ORDER BY id")?;
        for (waiting, _) in &mut drafts {
            let file = |r: &rusqlite::Row| Ok(DraftFile { id: r.get(0)?, name: r.get(1)?, kind: r.get(2)?, size: r.get::<_, i64>(3)? as u64 });
            waiting.draft.files = q.query_map([waiting.draft.id], file)?.collect::<rusqlite::Result<_>>()?;
        }
        Ok(drafts)
    }

    /// Fails when the draft is gone or waits to be sent, and when all its files would be larger than `most`.
    pub fn attach(&self, draft: i64, name: &str, kind: &str, data: &[u8], most: u64) -> Result<DraftFile> {
        let sql = "SELECT coalesce((SELECT sum(size) FROM draft_file WHERE draft = d.id), 0) FROM draft d WHERE id = ? AND send_at IS NULL";
        let before: i64 = self.0.query_row(sql, [draft], |r| r.get(0))?;
        let size = data.len() as u64;
        if before as u64 + size > most {
            return Err(Error::TooLarge(most));
        }
        let sql = "INSERT INTO draft_file (draft, name, kind, size, data) VALUES (?, ?, ?, ?, ?)";
        self.0.execute(sql, params![draft, name, kind, size as i64, data])?;
        let id = self.0.last_insert_rowid();
        self.0.execute("UPDATE draft SET revision = revision + 1 WHERE id = ?", [draft])?;
        Ok(DraftFile { id, name: name.into(), kind: kind.into(), size })
    }

    /// Does nothing once the draft is waiting to be sent.
    pub fn detach(&self, file: i64) -> Result<()> {
        self.0.execute("UPDATE draft SET revision = revision + 1 WHERE send_at IS NULL AND id = (SELECT draft FROM draft_file WHERE id = ?)", [file])?;
        self.0.execute("DELETE FROM draft_file WHERE id = ? AND draft IN (SELECT id FROM draft WHERE send_at IS NULL)", [file])?;
        Ok(())
    }

    pub fn files_to_send(&self, draft: i64) -> Result<Vec<OutgoingFile>> {
        let mut q = self.0.prepare_cached("SELECT name, kind, data FROM draft_file WHERE draft = ? ORDER BY id")?;
        let files = q.query_map([draft], |r| Ok(OutgoingFile { name: r.get(0)?, kind: r.get(1)?, data: r.get(2)? }))?;
        Ok(files.collect::<rusqlite::Result<_>>()?)
    }

    pub fn authors(&self, start: &str, account: Option<i64>, named: &[String], limit: u32) -> Result<Vec<Address>> {
        let start = start.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
        let mut q = self.0.prepare_cached(&format!(
            "SELECT max(from_name), from_address FROM email e
             WHERE (?3 IS NULL OR account = ?3) AND from_address != ''
                 AND (from_address LIKE ?1 || '%' ESCAPE '\\' OR from_name LIKE ?1 || '%' ESCAPE '\\' OR from_name LIKE '% ' || ?1 || '%' ESCAPE '\\'
                     OR lower(from_address) IN (SELECT value FROM json_each(?4)))
                 AND (?1 != '' OR lower(from_address) NOT IN (SELECT lower(email) FROM identity))
                 AND NOT {HIDDEN}
             GROUP BY lower(from_address) ORDER BY count(*) DESC, from_address LIMIT ?2"
        ))?;
        let rows = q.query_map(params![start, limit, account, json(&named)], |r| Ok(Address { name: r.get(0)?, email: r.get(1)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// People whose name or address has a word starting with `start`, most frequent first.
    pub fn people(&self, start: &str, limit: u32) -> Result<Vec<Address>> {
        let start = start.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
        let mut q = self.0.prepare_cached(
            "SELECT max(from_name), from_address FROM email
             WHERE from_address LIKE ?1 || '%' ESCAPE '\\' OR from_name LIKE ?1 || '%' ESCAPE '\\' OR from_name LIKE '% ' || ?1 || '%' ESCAPE '\\'
             GROUP BY lower(from_address) ORDER BY count(*) DESC, from_address LIMIT ?2",
        )?;
        let rows = q.query_map(params![start, limit], |r| Ok(Address { name: r.get(0)?, email: r.get(1)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn inbox_row(r: &Row) -> rusqlite::Result<InboxRow> {
    Ok(InboxRow {
        account: r.get(0)?,
        thread: r.get(1)?,
        from_name: r.get(2)?,
        from_address: r.get(3)?,
        subject: r.get(4)?,
        preview: r.get(5)?,
        received_at: r.get(6)?,
        flagged: r.get(7)?,
        has_attachment: r.get(8)?,
        messages: r.get(9)?,
        possible_spam: r.get(10)?,
    })
}

/// A conversation with mail that was searched for or is in a folder, described by the newest message that fits.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub row: InboxRow,
    pub seen: bool,
}

/// A message of a conversation: id, seen, and all its mailboxes.
pub type InThread = (String, bool, Vec<String>);

/// True for the message `e` when no conversation shows it.
const HIDDEN: &str = "EXISTS (SELECT 1 FROM email_mailbox em CROSS JOIN mailbox m ON m.account = em.account AND m.id = em.mailbox
    WHERE em.account = e.account AND em.email = e.id AND m.role IN ('junk', 'trash', 'drafts'))";

/// A conversation with new mail, and where it belongs.
pub struct NewMail {
    pub row: InboxRow,
    pub category: Category,
    pub priority: bool,
}

pub struct NewCount {
    pub account: i64,
    pub category: Category,
    pub priority: bool,
    pub count: u32,
}

impl NewMail {
    pub fn is_in(&self, section: Section) -> bool {
        match section {
            Section::New => self.category == Category::Primary,
            Section::Priority => self.category == Category::Primary && self.priority,
            Section::Other => self.category == Category::Primary && !self.priority,
            Section::Updates => self.category == Category::Updates,
            Section::Promotions => self.category == Category::Promotions,
            Section::Seen | Section::SeenPriority | Section::SeenOther => false,
        }
    }
}

/// Whether the conversation of the row `t` matters: what the user chose for it, or else what the model
/// says about its newest message. Null when it has not read any.
fn thread_priority(t: &str) -> String {
    format!("coalesce(
    (SELECT 1 FROM account WHERE id = {t}.account AND NOT priority),
    (SELECT c.priority FROM priority_choice c WHERE c.account = {t}.account AND c.thread = {t}.thread),
    (SELECT x.priority FROM email n INDEXED BY email_thread CROSS JOIN meaning x ON x.account = n.account AND x.email = n.id
     WHERE n.account = {t}.account AND n.thread = {t}.thread ORDER BY n.received_at DESC, n.id LIMIT 1))")
}

/// Whether the user has written to the sender of the row `e`, or in its conversation.
fn known(e: &str) -> String {
    format!("(EXISTS (SELECT 1 FROM written_to w WHERE w.address = {e}.from_address)
    OR EXISTS (SELECT 1 FROM written_in w WHERE w.account = {e}.account AND w.thread = {e}.thread))")
}

fn to_blob(numbers: &[f32]) -> Vec<u8> {
    numbers.iter().flat_map(|n| n.to_le_bytes()).collect()
}

fn from_blob(stored: &[u8]) -> Vec<f32> {
    stored.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

/// The group of one message `e`: what the user chose for the sender, then Primary for people and
/// conversations they have written to, then what the message says. Primary, if that group is off.
const CATEGORY: &str = "CASE WHEN (SELECT sorting FROM account WHERE id = e.account) THEN (SELECT shown_as FROM shown_category WHERE category = coalesce(
    (SELECT category FROM sender_rule WHERE address = e.from_address),
    CASE WHEN EXISTS (SELECT 1 FROM written_to w WHERE w.address = e.from_address)
        OR EXISTS (SELECT 1 FROM written_in w WHERE w.account = e.account AND w.thread = e.thread) THEN 0 END,
    e.category, 0)) ELSE 0 END";

/// The group of a conversation: that of its most important message in the inbox. `t` is a row with its
/// account and thread. The order of the tables is fixed, because the database would otherwise go through
/// all mail of the account each time.
fn thread_category(t: &str) -> String {
    format!("(
    SELECT min({CATEGORY}) FROM email e INDEXED BY email_thread
    CROSS JOIN email_mailbox em ON em.account = e.account AND em.email = e.id
    CROSS JOIN mailbox m ON m.account = em.account AND m.id = em.mailbox AND m.role = 'inbox'
    WHERE e.account = {t}.account AND e.thread = {t}.thread)")
}

fn category(stored: i64) -> Category {
    match stored {
        1 => Category::Updates,
        2 => Category::Promotions,
        _ => Category::Primary,
    }
}

/// The accounts ?1, or those in the unified inbox when it is empty, and how far back to look: with ?2, as far as
/// all of them have loaded.
const SHOWN: &str = "WITH chosen AS (
    SELECT id, CASE WHEN complete THEN NULL ELSE oldest END AS oldest FROM account
    WHERE CASE WHEN ?1 = '[]' THEN in_unified ELSE id IN (SELECT value FROM json_each(?1)) END
), shown AS MATERIALIZED (
    SELECT id, coalesce(CASE WHEN ?2 THEN (SELECT max(oldest) FROM chosen) ELSE oldest END, -9223372036854775808) AS cut FROM chosen
)";

/// The messages in the inbox of every conversation with new mail. The newest of each has position 1.
fn new_threads() -> String {
    format!("{SHOWN}, unseen AS MATERIALIZED (
    SELECT DISTINCT e.account, e.thread, s.cut FROM shown s CROSS JOIN email e INDEXED BY email_unseen ON e.account = s.id
    WHERE e.seen = 0 AND e.received_at >= s.cut AND {} AND NOT {}
), threads AS (
    SELECT e.account, e.id, e.thread, e.received_at,
        row_number() OVER (PARTITION BY e.account, e.thread ORDER BY e.received_at DESC, e.id) AS position,
        max(e.flagged) OVER t AS any_flagged,
        max(e.has_attachment) OVER t AS any_attachment,
        max(e.possible_spam) OVER t AS any_possible_spam,
        min({CATEGORY}) OVER t AS thread_category,
        count(*) OVER t AS messages
    FROM unseen u CROSS JOIN email e INDEXED BY email_thread ON e.account = u.account AND e.thread = u.thread
    WHERE e.received_at >= u.cut AND {}
    WINDOW t AS (PARTITION BY e.account, e.thread)
)", in_inbox("e"), asleep("e"), in_inbox("e"))
}

/// Whether the conversation of the row `t` is snoozed.
fn asleep(t: &str) -> String {
    format!("EXISTS (SELECT 1 FROM snooze z WHERE z.account = {t}.account AND z.thread = {t}.thread AND z.asleep)")
}

const ROW: &str = "account, thread, from_name, from_address, subject, preview, received_at,
    any_flagged, any_attachment, messages, any_possible_spam";

fn json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("only plain data is stored")
}

fn from_json<T: serde::de::DeserializeOwned>(r: &Row, column: usize) -> rusqlite::Result<Option<T>> {
    let Some(text) = r.get::<_, Option<String>>(column)? else { return Ok(None) };
    let bad = |e| rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, Box::new(e));
    serde_json::from_str(&text).map(Some).map_err(bad)
}

/// Actions the server has not seen yet, by message.
fn waiting(db: &Connection, account: i64) -> Result<HashMap<String, Vec<EmailUpdate>>> {
    let mut waiting: HashMap<String, Vec<EmailUpdate>> = HashMap::new();
    for p in pending(db, account)? {
        waiting.entry(p.email).or_default().push(p.update);
    }
    Ok(waiting)
}

fn pending(db: &Connection, account: i64) -> Result<Vec<Pending>> {
    let mut q = db.prepare_cached("SELECT id, email, action FROM pending WHERE account = ? ORDER BY id")?;
    let rows = q.query_map([account], |r| {
        let update = from_json(r, 2)?.ok_or(rusqlite::Error::InvalidQuery)?;
        Ok(Pending { id: r.get(0)?, email: r.get(1)?, update })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Stores what the server says, then puts actions it has not seen yet back on top.
const IN_INBOX: &str = "EXISTS (
    SELECT 1 FROM email_mailbox em JOIN mailbox m ON m.account = em.account AND m.id = em.mailbox
    WHERE em.account = email.account AND em.email = email.id AND m.role = 'inbox')";

/// The same for a table with another name in the query.
fn in_inbox(email: &str) -> String {
    IN_INBOX.replace("= email.", &format!("= {email}."))
}

fn newest(db: &Connection, account: i64) -> Result<Option<i64>> {
    Ok(db.query_row("SELECT max(received_at) FROM email WHERE account = ?", [account], |r| r.get(0))?)
}

fn fresh(db: &Connection, account: i64) -> Result<Vec<(String, i64)>> {
    let mut q = db.prepare_cached("SELECT id, fresh FROM email WHERE account = ? AND fresh > 0")?;
    let rows = q.query_map([account], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Marks a message as just arrived, if it is unread and in the inbox. It wakes a snoozed conversation.
fn set_fresh(db: &Connection, account: i64, email: &str) -> Result<()> {
    let sql = format!("UPDATE email SET fresh = 1 WHERE account = ? AND id = ? AND seen = 0 AND {IN_INBOX}");
    if db.prepare_cached(&sql)?.execute(params![account, email])? > 0 {
        let sql = "DELETE FROM snooze WHERE account = ?1 AND thread = (SELECT thread FROM email WHERE account = ?1 AND id = ?2)";
        db.prepare_cached(sql)?.execute(params![account, email])?;
    }
    Ok(())
}

fn save_emails(db: &Connection, account: i64, emails: &[Email]) -> Result<()> {
    let mut insert = db.prepare_cached(
        "INSERT INTO email (account, id, thread, from_name, from_address, subject, preview,
            received_at, seen, flagged, has_attachment, possible_spam, category, recipients) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT DO UPDATE SET thread = excluded.thread, seen = excluded.seen, flagged = excluded.flagged,
             has_attachment = excluded.has_attachment, possible_spam = excluded.possible_spam, category = excluded.category,
             recipients = excluded.recipients",
    )?;
    let waiting = waiting(db, account)?;
    for e in emails {
        insert.execute(params![
            account, e.id, e.thread, e.from_name, e.from_address, e.subject, e.preview,
            e.received_at, e.seen, e.flagged, e.has_attachment, e.possible_spam, e.category as i64, json(&e.to)
        ])?;
        set_mailboxes_of(db, account, &e.id, &e.mailboxes)?;
        waiting.get(&e.id).into_iter().flatten().try_for_each(|update| apply(db, account, &e.id, update))?;
    }
    Ok(())
}

fn set_mailboxes_of(db: &Connection, account: i64, email: &str, mailboxes: &[String]) -> Result<()> {
    db.prepare_cached("DELETE FROM email_mailbox WHERE account = ? AND email = ?")?.execute(params![account, email])?;
    let mut insert = db.prepare_cached("INSERT OR IGNORE INTO email_mailbox (account, email, mailbox) VALUES (?, ?, ?)")?;
    for mailbox in mailboxes {
        insert.execute(params![account, email, mailbox])?;
    }
    Ok(())
}

fn apply(db: &Connection, account: i64, email: &str, update: &EmailUpdate) -> Result<()> {
    match update {
        EmailUpdate::Seen(on) => {
            db.prepare_cached("UPDATE email SET seen = ? WHERE account = ? AND id = ?")?.execute(params![on, account, email])?;
        }
        EmailUpdate::Flagged(on) => {
            db.execute("UPDATE email SET flagged = ? WHERE account = ? AND id = ?", params![on, account, email])?;
        }
        EmailUpdate::Mailboxes(to) => set_mailboxes_of(db, account, email, to)?,
        EmailUpdate::Move { add, remove } => {
            for (sql, mailboxes) in [
                ("DELETE FROM email_mailbox WHERE account = ? AND email = ? AND mailbox = ?", remove),
                ("INSERT OR IGNORE INTO email_mailbox (account, email, mailbox) SELECT account, id, ?3 FROM email WHERE account = ?1 AND id = ?2", add),
            ] {
                let mut q = db.prepare_cached(sql)?;
                mailboxes.iter().try_for_each(|m| q.execute(params![account, email, m]).map(|_| ()))?;
            }
        }
        EmailUpdate::Spam { spam, to } => {
            db.execute("UPDATE email SET possible_spam = ? WHERE account = ? AND id = ?", params![spam, account, email])?;
            set_mailboxes_of(db, account, email, to)?;
        }
    }
    Ok(())
}
