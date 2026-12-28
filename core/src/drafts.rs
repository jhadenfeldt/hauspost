//! Keeps drafts on the server too, where other programs show them, and brings theirs here.
//!
//! The one here comes first: writing never waits for the server. When a draft was changed in both
//! places, both versions stay.

use crate::backend::*;
use crate::engine::{MOST_SENT, file_kind, file_name, lock, now, readable, same};
use crate::log::note;
use crate::store::{Draft, DraftState, Sender, Source, Waiting};
use crate::rich::{clean, from_html, page, quote_to_html, split_quote, tidy, to_html, to_plain};
use crate::text::{Address, join, parse_addresses, with_forwarded, with_quote};
use crate::{Engine, Error, Result};
use std::collections::HashSet;

/// How many drafts of other programs are shown, the newest ones.
const MOST_DRAFTS: usize = 100;
/// How long nothing was written, in seconds, before a draft on screen goes to the server.
const REST: i64 = 20;

impl Engine {
    /// The draft is no longer on screen, so it can go to the server, or away when it is gone there.
    pub fn close_draft(&self, id: i64) {
        lock(&self.on_screen).remove(&id);
    }

    /// Accounts whose server does not have every draft as it is here.
    pub fn accounts_with_changed_drafts(&self) -> Result<Vec<i64>> {
        let store = self.store();
        let changed = store.drafts()?.into_iter().map(|(d, _)| d).filter(is_to_store).map(|d| d.draft.account);
        let mut accounts: Vec<i64> = changed.chain(store.accounts_with_gone_drafts()?).collect();
        accounts.sort_unstable();
        accounts.dedup();
        Ok(accounts)
    }

    pub(crate) fn has_changed_drafts(&self, account: i64) -> Result<bool> {
        Ok(self.accounts_with_changed_drafts()?.contains(&account))
    }

    /// The caller holds the exchange lock. A server that does not go along only means that its drafts stay apart.
    pub(crate) fn sync_drafts(&self, account: i64, remote: &str, mailboxes: &[Mailbox], backend: &dyn Backend) -> Result<()> {
        match self.exchange_drafts(account, remote, mailboxes, backend) {
            Err(Error::Protocol(why)) => {
                note!("  drafts: refused: {why}");
                Ok(())
            }
            other => other,
        }
    }

    fn exchange_drafts(&self, account: i64, remote: &str, mailboxes: &[Mailbox], backend: &dyn Backend) -> Result<()> {
        let mut senders = self.senders()?;
        senders.retain(|s| s.account == account);
        if senders.is_empty() {
            return Ok(()); // nothing can be written here
        }
        let mut mailbox = mailboxes.iter().find(|m| m.role.as_deref() == Some(Role::Drafts.as_str())).map(|m| m.id.clone());
        let there = mailbox.as_ref().map(|m| backend.draft_ids(remote, m)).transpose()?.unwrap_or_default();
        self.follow_server(account, &there)?;
        self.fetch_drafts(account, remote, &there, &senders, backend)?;
        self.store_drafts(account, remote, &mut mailbox, &senders, backend)?;

        let gone = self.store().gone_drafts(account)?;
        if !gone.is_empty() {
            backend.remove_drafts(remote, &gone)?;
            self.store().forget_gone_drafts(account, &gone)?;
            note!("  {} drafts removed on the server", gone.len());
        }
        Ok(())
    }

    /// Lets go of drafts that the server no longer has: another program changed, sent or discarded them.
    fn follow_server(&self, account: i64, there: &[String]) -> Result<()> {
        let there: HashSet<&String> = there.iter().collect();
        let store = self.store(); // held, so that nobody opens one of them meanwhile
        for (d, send_at) in store.drafts()? {
            let is_gone = d.draft.account == account && d.remote.as_ref().is_some_and(|remote| !there.contains(remote));
            if !is_gone {
                continue;
            }
            if let Some(send_at) = send_at {
                // Hours may have passed since it was put off. Another program may have sent it.
                if send_at > now() && !d.tried {
                    store.part_draft(d.draft.id)?;
                    store.reopen_draft(d.draft.id, Some("another mail app changed, sent or deleted it"))?;
                }
                continue;
            }
            if d.is_changed() {
                store.part_draft(d.draft.id)?;
            } else if !lock(&self.on_screen).contains(&d.draft.id) {
                store.forget_draft(d.draft.id)?;
            }
        }
        Ok(())
    }

    /// Brings drafts here that other programs left on the server.
    fn fetch_drafts(&self, account: i64, remote: &str, there: &[String], senders: &[Sender], backend: &dyn Backend) -> Result<()> {
        let (ours, gone) = {
            let store = self.store();
            (store.drafts()?.into_iter().map(|(d, _)| d).filter(|d| d.draft.account == account).collect::<Vec<_>>(), store.gone_drafts(account)?)
        };
        let known: HashSet<&String> = ours.iter().filter_map(|d| d.remote.as_ref()).chain(&gone).collect();
        let mut new: Vec<String> = there.iter().take(MOST_DRAFTS).filter(|id| !known.contains(id)).cloned().collect();
        new.retain(|id| !lock(&self.passed_over).contains(&(account, id.clone())));
        for ids in new.chunks(20) {
            for draft in backend.read_drafts(remote, ids)? {
                let of_ours = |d: &&Waiting| draft.message_id.starts_with(&d.message_id);
                match ours.iter().find(of_ours) {
                    // On its way out, or an answer from the server got lost.
                    Some(d) if d.draft.state == DraftState::Waiting => {}
                    Some(d) if d.storing => self.store().stored_draft(account, d.draft.id, &draft.id, None)?,
                    _ => match self.fetch_draft(account, remote, &draft, senders, backend) {
                        Err(Error::Protocol(why)) => {
                            note!("  a draft on the server is not shown: {why}");
                            lock(&self.passed_over).insert((account, draft.id.clone()));
                        }
                        other => other?,
                    },
                }
            }
        }
        Ok(())
    }

    fn fetch_draft(&self, account: i64, remote: &str, d: &StoredDraft, senders: &[Sender], backend: &dyn Backend) -> Result<()> {
        // Editing it here would lose what is missing.
        if d.cut || d.files.iter().map(|f| f.size).sum::<u64>() > MOST_SENT {
            return Err(Error::Protocol("it is too large".into()));
        }
        let mut files = Vec::new();
        for file in &d.files {
            let data = backend.attachment(remote, &d.id, file)?;
            files.push(OutgoingFile { name: file_name(&file.name), kind: file_kind(&file.kind).into(), data });
        }
        let from = senders.iter().find(|s| same(&s.email, &d.from.email)).unwrap_or(&senders[0]);
        // The message it answers or passes on stays as it is, below what can be edited.
        let (own, layout) = d.html.as_deref().map_or(("", ""), |html| split_quote(html).unwrap_or((html, "")));
        let rich = from_html(own).trimmed();
        let layout = clean(layout, true).trim().to_string();
        let layout = if layout.is_empty() { layout } else { layout + "\n" };
        let quote = from_html(&layout).trimmed().text;
        let draft = Draft {
            id: 0,
            account,
            identity: from.identity.clone(),
            to: join(&d.to),
            cc: join(&d.cc),
            bcc: join(&d.bcc),
            subject: d.subject.clone(),
            body: if d.html.is_some() { rich.text } else { readable(d.text.clone(), None, "") },
            styles: rich.spans,
            // What is empty would count as removed.
            quote_intro: String::new(),
            quote: if quote.is_empty() && !layout.is_empty() { "…".into() } else { quote },
            quote_formatted: !layout.is_empty(),
            // Its text already has the marks of a quote.
            forwarded: !layout.is_empty(),
            files: Vec::new(),
            on_server: true,
            formatted: d.html.is_some() && !rich.complete,
            updated_at: d.saved_at,
            state: DraftState::Writing,
            send_at: None,
            error: None,
        };
        // It belongs to a conversation, but which message it answers is not known.
        let source = (!d.in_reply_to.is_empty()).then(|| Source {
            account,
            thread: String::new(),
            email: String::new(),
            in_reply_to: d.in_reply_to.clone(),
            references: d.references.clone(),
        });
        self.store().import_draft(&draft, &layout, source.as_ref(), &d.id, &files)
    }

    /// Puts drafts on the server that were written here.
    fn store_drafts(&self, account: i64, remote: &str, mailbox: &mut Option<String>, senders: &[Sender], backend: &dyn Backend) -> Result<()> {
        let mut changed: Vec<Waiting> = self.store().drafts()?.into_iter().map(|(d, _)| d).collect();
        changed.retain(|d| {
            let is_resting = d.draft.updated_at <= now() / 1000 - REST;
            d.draft.account == account && is_to_store(d) && (is_resting || !lock(&self.on_screen).contains(&d.draft.id))
        });
        for d in changed {
            let place = match mailbox {
                Some(place) => place,
                None => mailbox.insert(backend.create_mailbox(remote, "Drafts", Role::Drafts)?),
            };
            let from = senders.iter().find(|s| s.identity == d.draft.identity).unwrap_or(&senders[0]);
            let mail = Outgoing {
                // Not the one it is sent with, or the two could be taken for each other.
                message_id: format!("{}.draft@{}", d.message_id, from.email.rsplit('@').next().unwrap_or_default()),
                identity: from.identity.clone(),
                from: Address { name: from.name.clone(), email: from.email.clone() },
                ..self.outgoing(&d, &|field| Ok(complete_addresses(field)))?
            };
            self.store().storing_draft(d.draft.id)?;
            match backend.store_draft(remote, &mail, place) {
                Ok(id) => self.store().stored_draft(account, d.draft.id, &id, Some(d.revision))?,
                Err(Error::Protocol(why)) => {
                    note!("  a draft was refused: {why}");
                    self.store().refused_draft(d.draft.id, d.revision)?;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// What a draft says, without its sender and message id.
    pub(crate) fn outgoing(&self, waiting: &Waiting, read: &dyn Fn(&str) -> Result<Vec<Address>>) -> Result<Outgoing> {
        let (draft, source) = (&waiting.draft, waiting.source.as_ref());
        let styles = tidy(&draft.body, &draft.styles);
        let html = if styles.is_empty() && !draft.quote_formatted {
            None // plain text stays plain
        } else {
            let quote = match self.store().quote_html(draft.id)? {
                quote if !quote.is_empty() => quote,
                _ if draft.quote.is_empty() && draft.quote_intro.is_empty() => String::new(),
                _ => quote_to_html(&draft.quote_intro, &draft.quote, None, draft.forwarded),
            };
            Some(page(&to_html(&draft.body, &styles), &quote))
        };
        let calendar = self.store().calendar(draft.id)?;
        Ok(Outgoing {
            message_id: String::new(),
            identity: String::new(),
            from: Address::default(),
            to: read(&draft.to)?,
            cc: read(&draft.cc)?,
            bcc: read(&draft.bcc)?,
            subject: draft.subject.trim().replace(['\r', '\n'], " "),
            text: (if draft.forwarded { with_forwarded } else { with_quote })(&to_plain(&draft.body, &styles), &draft.quote_intro, &draft.quote),
            html,
            calendar,
            files: self.store().files_to_send(draft.id)?,
            in_reply_to: source.map(|s| s.in_reply_to.clone()).unwrap_or_default(),
            references: source.map(|s| s.references.clone()).unwrap_or_default(),
            answers: source.filter(|s| s.account == draft.account && !s.email.is_empty()).map(|s| s.email.clone()),
        })
    }

}

fn is_to_store(d: &Waiting) -> bool {
    let w = &d.draft;
    let is_empty = [&w.to, &w.cc, &w.bcc, &w.subject, &w.body, &w.quote].iter().all(|text| text.trim().is_empty()) && w.files.is_empty();
    // One that was emptied replaces what the server has.
    w.state == DraftState::Writing && d.is_changed() && (!is_empty || d.remote.is_some())
}

/// The addresses in a field that may not be finished yet.
fn complete_addresses(field: &str) -> Vec<Address> {
    parse_addresses(field).unwrap_or_else(|_| field.split([',', ';', '\n']).filter_map(|part| parse_addresses(part).ok()).flatten().collect())
}
