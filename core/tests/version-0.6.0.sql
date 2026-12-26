-- What version 0.3.0 stored. Do not change.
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
-- For notifications: 1 when it has just arrived, 2 once the user was told, 0 when there is no need.
ALTER TABLE email ADD COLUMN fresh INTEGER NOT NULL DEFAULT 0;
CREATE INDEX email_fresh ON email (account) WHERE fresh > 0;
PRAGMA user_version = 3;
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
-- Which group mail of each group appears in: Primary, for one that the user turned off.
CREATE TABLE shown_category (category INTEGER PRIMARY KEY, shown_as INTEGER NOT NULL);
INSERT INTO shown_category VALUES (0, 0), (1, 1), (2, 2);
PRAGMA user_version = 5;
INSERT INTO account (id, session_url, username, remote_id, name, personal, cursor, complete) VALUES (1, 'https://example.org/jmap/session', 'user@example.org', 'a', 'Home', 1, '1', 1);
INSERT INTO mailbox VALUES (1, 'in', 'Inbox', NULL, 'inbox');
INSERT INTO email VALUES (1, 'e1', 't1', 'Nora', 'nora@example.org', 'Keys', 'Hello', 1, 0, 0, 0, 0, 0, 0);
INSERT INTO email_mailbox VALUES (1, 'e1', 'in');
INSERT INTO body VALUES (1, 'e1', 'Hello', NULL, NULL);
INSERT INTO pending (account, email, action) VALUES (1, 'e1', '{"flagged":false}');
INSERT INTO draft (account, identity, recipients, cc, bcc, subject, body, quote_intro, quote, updated_at, message_id) VALUES (1, '1', 'nora@example.org', '', '', 'Re: Keys', 'Thanks', '', '', 1, 'x');
