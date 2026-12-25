-- What version 0.1.0 stored. Do not change.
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
INSERT INTO account (id, session_url, username, remote_id, name, personal, cursor, complete) VALUES (1, 'https://example.org/jmap/session', 'user@example.org', 'a', 'Home', 1, '1', 1);
INSERT INTO mailbox VALUES (1, 'in', 'Inbox', NULL, 'inbox');
INSERT INTO email VALUES (1, 'e1', 't1', 'Nora', 'nora@example.org', 'Keys', 'Hello', 1, 0, 0, 0);
INSERT INTO email_mailbox VALUES (1, 'e1', 'in');
INSERT INTO body VALUES (1, 'e1', 'Hello', NULL);
INSERT INTO pending (account, email, action) VALUES (1, 'e1', '{"flagged":false}');
