//! Guesses from a message's headers which group of the inbox it belongs in.
//!
//! When in doubt it says Primary, because a personal message that is hidden does more harm than
//! a newsletter that is not. Whom the user writes to is not known here; the store adds that.

use crate::backend::Category;

/// What [`categorize`] looks at. Header values are as they came, and `None` when missing.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Hints<'a> {
    pub from: &'a str,
    pub subject: &'a str,
    pub list_unsubscribe: Option<&'a str>,
    pub list_id: Option<&'a str>,
    /// Only on lists that people can write to.
    pub list_post: Option<&'a str>,
    pub precedence: Option<&'a str>,
    pub auto_submitted: Option<&'a str>,
    /// Added by services that send in bulk, so that complaints reach them.
    pub feedback_id: Option<&'a str>,
}

/// Codes, passwords and invitations: written by machines, but someone is waiting for them.
const URGENT: [&str; 32] = [
    "password", "passwort", "kennwort", "verification", "verify", "security alert", "security code", "login code", "log in",
    "sign-in", "sign in", "one-time", "confirm your email", "confirm your account", "invitation:", "delivery status notification",
    "bestätigungscode", "sicherheitscode", "sicherheitswarnung", "sicherheitshinweis", "anmeldecode", "zugangscode", "einmalcode",
    "einmal-code", "verifizier", "neue anmeldung", "e-mail-adresse bestätigen", "bestätigen sie ihre e-mail", "bestätige deine e-mail",
    "konto bestätigen", "einladung:", "new login",
];

const ADVERTISING: [&str; 27] = [
    "%", "newsletter", "rabatt", "gutschein", "angebot", "schnäppchen", "sparen", "gratis", "kostenlos", "versandkostenfrei",
    "nur heute", "nur noch", "jetzt sichern", "discount", "coupon", "voucher", "promo", "black friday", "cyber monday", " sale", "sale ",
    "free shipping", "special offer", "exclusive offer", "limited time", "last chance", "deals",
];

/// Things the user bought, booked or has to know. Beginnings of words, and long ones also inside of
/// words, as in "Stromrechnung".
const BUSINESS: [&str; 45] = [
    "rechnung", "quittung", "zahlung", "bestellung", "bestellt", "auftrag", "versand", "versendet", "lieferung", "geliefert", "zustellung",
    "zugestellt", "sendung", "paket", "retoure", "erstattung", "buchung", "reservierung", "termin", "erinnerung", "mahnung", "kontoauszug",
    "umsatz", "vertrag", "ticket", "abholbereit", "beleg", "invoice", "receipt", "payment", "order", "shipped", "shipping", "shipment",
    "delivery", "delivered", "package", "parcel", "refund", "booking", "reservation", "appointment", "reminder", "statement", "subscription",
];

/// Networks whose mail reports what other members did.
const SOCIAL: [&str; 14] = [
    "facebookmail.com", "linkedin.com", "xing.com", "instagram.com", "twitter.com", "x.com", "pinterest.com", "reddit.com",
    "redditmail.com", "tiktok.com", "youtube.com", "meetup.com", "nebenan.de", "discord.com",
];

/// Beginnings of addresses that nobody answers.
const MACHINES: [&str; 17] = [
    "noreply", "donotreply", "nichtantworten", "keineantwort", "notification", "benachrichtigung", "notify", "alert", "automat", "rechnung",
    "invoice", "receipt", "versand", "bestellung", "order", "shipping", "tracking",
];

const NEWSLETTERS: [&str; 7] = ["newsletter", "news", "marketing", "promo", "offers", "angebote", "deals"];

pub(crate) fn categorize(h: &Hints) -> Category {
    let from = h.from.trim().to_lowercase();
    let (user, domain) = from.rsplit_once('@').unwrap_or((&from, ""));
    let user = user.replace(['-', '_', '.'], ""); // no-reply, do_not_reply
    let subject = h.subject.to_lowercase();
    let says = |phrases: &[&str]| phrases.iter().any(|p| subject.contains(p));
    let value = |header: Option<&str>| header.unwrap_or_default().trim().to_lowercase();
    let (precedence, automatic) = (value(h.precedence), value(h.auto_submitted));
    let has = |header: Option<&str>| !value(header).is_empty();

    // Mail to a list that people write to. Newsletters may name a web page here, or "NO".
    if value(h.list_post).contains("mailto:") || (precedence == "list" && has(h.list_id)) {
        return Category::Updates;
    }
    let bulk = has(h.list_unsubscribe) || has(h.list_id) || has(h.feedback_id) || matches!(precedence.as_str(), "bulk" | "junk" | "list");
    // Mail that could not be delivered, and answers sent while someone is away.
    if !bulk && (automatic.starts_with("auto-replied") || matches!(user.as_str(), "mailerdaemon" | "postmaster")) {
        return Category::Primary;
    }
    let machine = MACHINES.iter().any(|m| user.starts_with(m)) || user.contains("noreply");
    let newsletter = NEWSLETTERS.iter().any(|n| user.starts_with(n));
    let social = SOCIAL.iter().any(|s| domain.strip_suffix(s).is_some_and(|rest| rest.is_empty() || rest.ends_with('.')));
    let written_by_machine = (has(h.auto_submitted) && !automatic.starts_with("no")) || machine;
    if !(bulk || written_by_machine || newsletter || social) {
        return Category::Primary;
    }

    let advertising = says(&ADVERTISING);
    if !advertising && (says(&URGENT) || is_code(&subject)) {
        return Category::Primary;
    }
    let business = subject.split(|c: char| !c.is_alphanumeric()).any(|word| {
        BUSINESS.iter().any(|b| word.starts_with(b) || (b.len() >= 7 && word.contains(b)))
    });
    if social || (business && !advertising) {
        return Category::Updates;
    }
    // Only advertising has to offer a way out.
    if newsletter || (bulk && advertising) || (has(h.list_unsubscribe) && !written_by_machine) {
        return Category::Promotions;
    }
    Category::Updates
}

/// "Your code is 123456", in the languages where the word is the same.
fn is_code(subject: &str) -> bool {
    let mut words = subject.split(|c: char| !c.is_alphanumeric());
    let digits = |w: &str| (4..=8).contains(&w.len()) && w.bytes().all(|b| b.is_ascii_digit());
    words.clone().any(|w| w.ends_with("code")) && words.any(digits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Category::*;

    const UNSUBSCRIBE: Option<&str> = Some(" <https://example.com/u/1>, <mailto:u@example.com>");

    #[test]
    fn sorts_realistic_mail() {
        let plain = Hints::default();
        let marketing = Hints { list_unsubscribe: UNSUBSCRIBE, feedback_id: Some("1:2:campaign:esp"), ..plain };
        let mailchimp = Hints { list_id: Some("Shop <a1.list-id.mcsv.example>"), precedence: Some("bulk"), ..marketing };
        let automatic = Hints { auto_submitted: Some("auto-generated"), ..plain };
        let github = Hints {
            list_unsubscribe: UNSUBSCRIBE, list_id: Some("owner/repo <repo.owner.github.com>"),
            list_post: Some("<mailto:reply+x@reply.github.com>"), precedence: Some("list"), ..plain
        };
        for (from, subject, headers, expected) in [
            // People
            ("nora@example.org", "Cabin keys for the weekend", plain, Primary),
            ("nora@example.org", "Rechnung für die Hütte", plain, Primary),
            ("info@tischler.example", "Ihr Auftrag, Rückfrage zum Termin", plain, Primary),
            ("nora@example.org", "Re: 50 % Rabatt?", Hints { auto_submitted: Some("no"), ..plain }, Primary),
            ("lars@firma.example", "Abwesend: Vertrag", Hints { auto_submitted: Some("auto-replied"), ..plain }, Primary),
            ("norea@example.org", "Hallo", plain, Primary),
            ("nora@example.org", "Einladung: Abendessen, Fr. 20. März", automatic, Primary),
            ("", "", plain, Primary),
            // Machines that someone is waiting for
            ("MAILER-DAEMON@mail.example.org", "Undelivered Mail Returned to Sender", Hints { auto_submitted: Some("auto-replied"), ..plain }, Primary),
            ("noreply@github.com", "[GitHub] Please verify your device", plain, Primary),
            ("no-reply@shop.example", "Passwort zurücksetzen", marketing, Primary),
            ("no-reply@shop.example", "Reset your password", automatic, Primary),
            ("no-reply@accounts.example", "Security alert for your account", Hints { feedback_id: Some("x"), ..plain }, Primary),
            ("noreply@bank.example", "Ihr Bestätigungscode", plain, Primary),
            ("login@app.example", "482913 is your code", marketing, Primary),
            ("noreply@app.example", "Dein Login-Code: 4711", automatic, Primary),
            // Receipts, deliveries, notices
            ("rechnung@telekom.example", "Ihre Festnetz-Rechnung für März", plain, Updates),
            ("noreply@stadtwerke.example", "Ihre Stromrechnung liegt bereit", automatic, Updates),
            ("versand@buchladen.example", "Versandbestätigung zu Ihrer Bestellung 2041", plain, Updates),
            ("noreply@paketdienst.example", "Ihr Paket kommt heute", marketing, Updates),
            ("shop@example.com", "Your receipt from Example", marketing, Updates),
            ("ship-confirm@store.example", "Your order has shipped", marketing, Updates),
            ("noreply@schule.example", "Neuer Elternbrief", plain, Updates),
            ("root@backup.example", "Nightly backup finished", automatic, Updates),
            ("notifications@service.example", "Weekly report", marketing, Updates),
            // Lists and networks
            ("notifications@github.com", "[owner/repo] Fix password reset (PR #12)", github, Updates),
            ("tomas@example.net", "[dev] Release 2.0?", Hints { list_id: Some("<dev.lists.example>"), list_post: Some("<mailto:dev@lists.example>"), ..plain }, Updates),
            ("petra@example.net", "Sommerfest", Hints { list_id: Some("<verein.example>"), precedence: Some("list"), ..plain }, Updates),
            ("messages-noreply@linkedin.com", "You have 3 new invitations", marketing, Updates),
            ("x@mail.instagram.com", "See what you missed", marketing, Updates),
            // Advertising
            ("newsletter@gartenmarkt.example", "Der Frühling ist da", plain, Promotions),
            ("hallo@mode.example", "Nur heute: 20 % auf alles", marketing, Promotions),
            ("service@moebel.example", "Kostenloser Versand auf Ihre Bestellung", marketing, Promotions),
            ("noreply@shop.example", "Mit Code 2024 sparen", marketing, Promotions),
            ("team@startup.example", "What we built in March", mailchimp, Promotions),
            ("writer@blog.example", "On walking", Hints { list_post: Some("<https://blog.example/p/walking>"), ..mailchimp }, Promotions),
            ("news@zeitung.example", "Das Wichtigste am Morgen", marketing, Promotions),
            ("deals@travel.example", "Last chance to book", marketing, Promotions),
            ("info@notx.com", "Hello from us", marketing, Promotions),
        ] {
            assert_eq!(categorize(&Hints { from, subject, ..headers }), expected, "{from}: {subject}");
        }
    }
}
