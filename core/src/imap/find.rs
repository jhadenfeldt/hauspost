//! Finds the servers of an email address, so that nobody has to type host names and ports.

use super::{Trust, setting, smtp, wire::Connection};
use crate::jmap::discover;
use crate::log::note;
use crate::{Error, Result};
use serde_json::Value;
use std::thread::{self, ScopedJoinHandle};
use std::time::Duration;
use url::Url;

const GMAIL: &str = "imaps://imap.gmail.com/?smtp=smtps%3A%2F%2Fsmtp.gmail.com";
const YAHOO: &str = "imaps://imap.mail.yahoo.com/?smtp=smtps%3A%2F%2Fsmtp.mail.yahoo.com";
/// Mozilla's list of what the large providers use.
const PROVIDERS: &str = "https://autoconfig.thunderbird.net/v1.1/";

/// Where one kind of mail server is, such as `imaps://mail.example.org`.
#[derive(Debug, Clone, PartialEq)]
struct Place {
    host: String,
    port: Option<u16>,
    /// Encryption starts after a first plain exchange, instead of right away.
    starttls: bool,
    /// The user name, when it is not the email address.
    login: Option<String>,
}

impl Place {
    fn url(&self, protocol: &str) -> Option<Url> {
        let scheme = if self.starttls { format!("{protocol}+starttls") } else { format!("{protocol}s") };
        let port = self.port.map(|p| format!(":{p}")).unwrap_or_default();
        let mut url = Url::parse(&format!("{scheme}://{}{port}/", self.host)).ok()?;
        url.host_str().filter(|h| !h.is_empty())?;
        if let Some(login) = &self.login {
            url.query_pairs_mut().append_pair("login", login);
        }
        Some(url)
    }
}

fn join(imap: &Place, smtp: Option<&Place>) -> Option<Url> {
    let mut url = imap.url("imap")?;
    if let Some(smtp) = smtp.and_then(|s| s.url("smtp")) {
        url.query_pairs_mut().append_pair("smtp", smtp.as_str());
    }
    Some(url)
}

pub fn is_gmail(server: &Url) -> bool {
    matches!(server.host_str(), Some("imap.gmail.com" | "imap.googlemail.com"))
}

fn gmail() -> Url {
    Url::parse(GMAIL).expect("this address is valid")
}

fn is_yahoo(server: &Url) -> bool {
    server.host_str() == Some("imap.mail.yahoo.com")
}

fn yahoo() -> Url {
    Url::parse(YAHOO).expect("this address is valid")
}

/// Yahoo has a domain for each country, such as yahoo.de and yahoo.co.uk. The Japanese one belongs
/// to another company, with servers of its own.
fn is_at_yahoo(domain: &str) -> bool {
    let country = domain.strip_prefix("yahoo.").is_some_and(|end| match end.split('.').collect::<Vec<_>>()[..] {
        ["com"] => true,
        ["co", "jp"] | ["jp"] => false,
        [country] | ["co" | "com", country] => country.len() == 2,
        _ => false,
    });
    country || matches!(domain, "ymail.com" | "rocketmail.com" | "myyahoo.com")
}

/// Whether the server only takes passwords that it made up itself, which it shows with spaces.
pub fn wants_app_password(server: &Url) -> bool {
    is_gmail(server) || is_yahoo(server)
}

fn domain_of(address: &str) -> Result<String> {
    let domain = address.trim().rsplit_once('@').map(|(_, d)| d.to_ascii_lowercase());
    // Only what can be a host name, because it becomes part of addresses here.
    let is_name = |d: &String| !d.is_empty() && d.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-'));
    domain.filter(is_name).ok_or_else(|| Error::ServerNotFound(address.to_string()))
}

/// Finds the server for an address, or checks what the user typed. JMAP comes first and then
/// IMAP. Sends no password, and tells nobody more than the domain.
pub fn find_server(address: &str, server: Option<&str>) -> Result<Url> {
    if let Some(typed) = server.map(str::trim).filter(|s| !s.is_empty()) {
        if typed.starts_with("imap")
            && let Ok(url) = Url::parse(typed)
            && url.has_host()
        {
            return check(url);
        }
        return discover(address, Some(typed)).or_else(|e| at_host(address, typed).ok_or(e));
    }
    let domain = domain_of(address)?;
    if matches!(domain.as_str(), "gmail.com" | "googlemail.com") {
        return Ok(gmail());
    }
    if is_at_yahoo(&domain) {
        return Ok(yahoo());
    }
    // At the same time, because either can take a while to fail. JMAP does not wait for the other.
    let published = thread::spawn({
        let (address, domain) = (address.to_string(), domain.clone());
        move || published(&address, &domain)
    });
    // Many web sites send any address on to a page without encryption. That says nothing about IMAP.
    let without_jmap = match discover(address, None) {
        Ok(url) => return Ok(url),
        Err(e) => e,
    };
    if let Some(url) = published.join().ok().flatten() {
        return Ok(url);
    }
    // From here on, others learn which domain it is.
    let listed = |domain: &str| ask(&format!("{PROVIDERS}{domain}")).and_then(|xml| read_config(&xml, address));
    if let Some(url) = listed(&domain) {
        return Ok(url);
    }
    let exchangers = exchangers(&domain);
    if exchangers.iter().any(|h| h.ends_with(".google.com") || h.ends_with(".googlemail.com")) {
        return Ok(gmail());
    }
    if let Some(url) = exchangers.first().and_then(|host| listed(provider(host))) {
        return Ok(url);
    }
    let own = exchangers.first().unwrap_or(&domain);
    let hosts = |name: &str| [format!("{name}.{domain}"), format!("mail.{domain}"), domain.clone(), own.clone()];
    guess(&hosts("imap"), &hosts("smtp"), None).ok_or(without_jmap)
}

/// Sees whether there really is a mail server, before anyone is asked for a password.
fn check(url: Url) -> Result<Url> {
    Connection::open(&url, &Trust::default())?;
    Ok(url)
}

/// What a typed host name leads to.
fn at_host(address: &str, typed: &str) -> Option<Url> {
    let url = Url::parse(&if typed.contains("://") { typed.to_string() } else { format!("https://{typed}") }).ok()?;
    let host = url.host_str()?.to_string();
    if host == "imap.gmail.com" {
        return Some(gmail());
    }
    if host == "imap.mail.yahoo.com" {
        return Some(yahoo());
    }
    let mut smtp = vec![host.clone()];
    smtp.extend(host.strip_prefix("imap.").map(|rest| format!("smtp.{rest}")));
    smtp.extend(domain_of(address).ok().map(|d| format!("smtp.{d}")));
    guess(&[host], &smtp, url.port())
}

/// Tries the usual ports of these hosts, all at once. The first ones are preferred.
fn guess(imap: &[String], smtp: &[String], port: Option<u16>) -> Option<Url> {
    fn try_all(protocol: &'static str, hosts: &[String], port: Option<u16>) -> Option<Place> {
        let places = [false, true].iter().flat_map(|starttls| {
            hosts.iter().map(|host| Place { host: host.clone(), port, starttls: *starttls, login: None })
        });
        let works = move |place: &Place| {
            place.url(protocol).is_some_and(|url| match protocol {
                "imap" => Connection::open(&url, &Trust::default()).is_ok(),
                _ => smtp::open(&url, &Trust::default()).is_ok(),
            })
        };
        thread::scope(|s| {
            let tries: Vec<ScopedJoinHandle<Option<Place>>> = places.map(|p| s.spawn(move || works(&p).then_some(p))).collect();
            tries.into_iter().filter_map(|t| t.join().ok().flatten()).next()
        })
    }
    thread::scope(|s| {
        let sending = s.spawn(|| try_all("smtp", smtp, None));
        let imap = try_all("imap", imap, port);
        let smtp = sending.join().ok().flatten();
        join(&imap?, smtp.as_ref())
    })
}

// ---- What others publish ----

fn ask(url: &str) -> Option<String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(10)))
        .user_agent("Hauspost")
        .build()
        .into();
    let response = agent.get(url).header("Accept", "application/dns-json, text/xml, */*").call();
    let host = url.split('/').nth(2).unwrap_or_default();
    note!("find: ask {host}: {}", response.as_ref().map_or_else(ToString::to_string, |_| "answered".into()));
    response.ok()?.body_mut().read_to_string().ok()
}

/// Asks the domain itself for its settings.
fn published(address: &str, domain: &str) -> Option<Url> {
    let places = [
        format!("https://autoconfig.{domain}/mail/config-v1.1.xml"),
        format!("https://{domain}/.well-known/autoconfig/mail/config-v1.1.xml"),
    ];
    thread::scope(|s| {
        let asked: Vec<_> = places.iter().map(|url| s.spawn(|| read_config(&ask(url)?, address))).collect();
        asked.into_iter().filter_map(|a| a.join().ok().flatten()).next()
    })
}

/// Reads the file format that Thunderbird introduced for this. A password is never sent
/// without encryption, so servers that ask for that are ignored.
fn read_config(xml: &str, address: &str) -> Option<Url> {
    let document = roxmltree::Document::parse(xml).ok()?;
    let (local, domain) = address.trim().rsplit_once('@')?;
    let fill = |s: &str| {
        s.trim().replace("%EMAILADDRESS%", address.trim()).replace("%EMAILLOCALPART%", local).replace("%EMAILDOMAIN%", domain)
    };
    let find = |element: &str, kind: &str| {
        let servers = document.descendants().filter(|n| n.has_tag_name(element) && n.attribute("type") == Some(kind));
        let mut places: Vec<Place> = servers
            .filter_map(|n| {
                let text = |name| n.children().find(|c| c.has_tag_name(name)).and_then(|c| c.text()).map(fill);
                let mut ways = n.children().filter(|c| c.has_tag_name("authentication")).filter_map(|c| c.text()).peekable();
                if ways.peek().is_some() && !ways.any(|w| matches!(w.trim(), "password-cleartext" | "plain")) {
                    return None;
                }
                Some(Place {
                    host: text("hostname")?,
                    port: text("port").and_then(|p| p.parse().ok()),
                    starttls: match text("socketType")?.as_str() {
                        "SSL" => false,
                        "STARTTLS" => true,
                        _ => return None,
                    },
                    login: text("username").filter(|u| !u.eq_ignore_ascii_case(address.trim())),
                })
            })
            .collect();
        places.sort_by_key(|p| p.starttls);
        places.into_iter().next()
    };
    let url = join(&find("incomingServer", "imap")?, find("outgoingServer", "smtp").as_ref())?;
    Some(match url {
        url if is_gmail(&url) => gmail(),
        url if is_yahoo(&url) => yahoo(),
        url => url,
    })
}

/// The hosts that receive mail for a domain, best first. Android has no way to look these up,
/// so this asks a public server.
fn exchangers(domain: &str) -> Vec<String> {
    let answer = ask(&format!("https://cloudflare-dns.com/dns-query?type=MX&name={domain}"));
    read_exchangers(&answer.unwrap_or_default())
}

fn read_exchangers(answer: &str) -> Vec<String> {
    let answer: Value = serde_json::from_str(answer).unwrap_or_default();
    let mut hosts: Vec<(u16, String)> = answer["Answer"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["type"] == 15)
        .filter_map(|a| {
            let (preference, host) = a["data"].as_str()?.split_once(' ')?;
            Some((preference.parse().ok()?, host.trim_end_matches('.').to_ascii_lowercase()))
        })
        .filter(|(_, host)| !host.is_empty())
        .collect();
    hosts.sort();
    hosts.into_iter().map(|(_, host)| host).collect()
}

/// `mx1.provider.example` belongs to `provider.example`.
fn provider(host: &str) -> &str {
    host.rmatch_indices('.').nth(1).map_or(host, |(at, _)| &host[at + 1..])
}

/// The server address for signing in with this user name, which may not be the email address.
pub fn with_login(server: &Url, address: &str, username: &str) -> Url {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    if same(username, setting(server, "login").as_deref().unwrap_or(address)) {
        return server.clone();
    }
    let smtp = setting(server, "smtp").and_then(|s| Url::parse(&s).ok());
    let mut url = server.clone();
    url.set_query(None);
    if !same(username, address) {
        url.query_pairs_mut().append_pair("login", username);
    }
    if let Some(mut smtp) = smtp {
        smtp.set_query(None); // the same one
        url.query_pairs_mut().append_pair("smtp", smtp.as_str());
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gmail_needs_no_questions() {
        for address in ["someone@gmail.com", " Some.One@GoogleMail.com "] {
            let url = find_server(address, None).unwrap();
            assert!(is_gmail(&url));
            assert_eq!(setting(&url, "smtp").as_deref(), Some("smtps://smtp.gmail.com"));
        }
        for bad in ["", "me", "me@", "me@a/b", "me@a?b"] {
            assert!(matches!(find_server(bad, None), Err(Error::ServerNotFound(_))), "{bad}");
        }
    }

    #[test]
    fn yahoo_needs_no_questions() {
        for address in ["someone@yahoo.com", "someone@Yahoo.de", "someone@yahoo.co.uk", "someone@yahoo.com.br", "someone@ymail.com"] {
            let url = find_server(address, None).unwrap();
            assert!(is_yahoo(&url) && wants_app_password(&url), "{address}");
            assert_eq!(setting(&url, "smtp").as_deref(), Some("smtps://smtp.mail.yahoo.com"));
        }
        for other in ["yahoo.co.jp", "yahoo.example", "yahoo.com.example.net", "notyahoo.com", "mail.yahoo.com"] {
            assert!(!is_at_yahoo(other), "{other}");
        }
    }

    #[test]
    fn reads_published_settings() {
        let server = |kind: &str, protocol: &str, host: &str, port: u16, socket: &str, way: &str, user: &str| {
            format!(
                "<{kind}Server type=\"{protocol}\"><hostname>{host}</hostname><port>{port}</port><socketType>{socket}</socketType>\
                 <authentication>{way}</authentication><username>{user}</username></{kind}Server>"
            )
        };
        let config = |servers: &[String]| {
            format!("<?xml version=\"1.0\"?><clientConfig version=\"1.1\"><emailProvider id=\"x\">{}</emailProvider></clientConfig>", servers.concat())
        };
        let read = |servers: &[String]| read_config(&config(servers), "jo@example.net").map(|u| u.to_string());
        let found = read(&[
            server("incoming", "pop3", "pop.example.net", 995, "SSL", "password-cleartext", "%EMAILADDRESS%"),
            server("incoming", "imap", "old.example.net", 143, "plain", "password-cleartext", "%EMAILADDRESS%"),
            server("incoming", "imap", "imap.%EMAILDOMAIN%", 143, "STARTTLS", "password-cleartext", "%EMAILADDRESS%"),
            server("incoming", "imap", "imap.%EMAILDOMAIN%", 993, "SSL", "password-cleartext", "%EMAILLOCALPART%"),
            server("outgoing", "smtp", "smtp.example.net", 587, "STARTTLS", "password-cleartext", "%EMAILADDRESS%"),
        ]);
        assert_eq!(found.as_deref(), Some("imaps://imap.example.net:993/?login=jo&smtp=smtp%2Bstarttls%3A%2F%2Fsmtp.example.net%3A587%2F"));
        assert_eq!(read(&[server("incoming", "imap", "imap.example.net", 143, "plain", "password-cleartext", "x")]), None);
        assert_eq!(read(&[server("incoming", "imap", "imap.example.net", 993, "SSL", "OAuth2", "x")]), None);
        assert_eq!(read_config("<html>Not found</html>", "jo@example.net"), None);
        assert_eq!(read_config("not found", "jo@example.net"), None);
    }

    #[test]
    fn reads_where_mail_goes() {
        let answer = r#"{"Status":0,"Answer":[{"name":"x","type":15,"data":"20 alt1.aspmx.l.google.com."},
            {"name":"x","type":5,"data":"y."},{"name":"x","type":15,"data":"5 ASPMX.L.google.com."}]}"#;
        assert_eq!(read_exchangers(answer), ["aspmx.l.google.com", "alt1.aspmx.l.google.com"]);
        assert!(read_exchangers("").is_empty() && read_exchangers(r#"{"Answer":[{"type":15,"data":"0 ."}]}"#).is_empty());
        assert_eq!((provider("mx1.mail.example.net"), provider("example.net")), ("example.net", "example.net"));
    }

    #[test]
    fn keeps_another_user_name() {
        let found = Url::parse("imaps://a.example/?login=x&smtp=smtps%3A%2F%2Fb.example%2F%3Flogin%3Dy").unwrap();
        let settings = |username: &str| {
            let url = with_login(&found, "jo@a.example", username);
            (setting(&url, "login"), setting(&url, "smtp").unwrap())
        };
        assert_eq!(settings("X"), (Some("x".into()), "smtps://b.example/?login=y".into())); // as it was found
        assert_eq!(settings("jo smith"), (Some("jo smith".into()), "smtps://b.example/".into()));
        assert_eq!(settings("jo@a.example"), (None, "smtps://b.example/".into()));
    }
}
