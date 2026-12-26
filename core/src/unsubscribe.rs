//! How to get no more mail from a newsletter or a mailing list, from the headers that it carries for this.

use crate::log::{note, went};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use url::{Host, Url};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Unsubscribe {
    /// One request does it, without a page to look at (RFC 8058).
    OneClick { url: String },
    /// A message to this address does it.
    Mail { to: String, subject: String, body: String },
    /// Only a web page, on which the user has to go on.
    Page { url: String },
}

/// Finds the easiest way in the values of List-Unsubscribe and List-Unsubscribe-Post.
pub(crate) fn find(list: &str, post: &str) -> Option<Unsubscribe> {
    // Each address is in angle brackets. Long ones can be folded, and white space is no part of them.
    let addresses = list.split('<').skip(1).filter_map(|part| part.split_once('>'));
    let urls: Vec<Url> = addresses.filter_map(|(url, _)| Url::parse(&url.split_whitespace().collect::<String>()).ok()).collect();
    let page = urls.iter().find(|u| u.scheme() == "https" && is_public(u));
    let one_click = post.trim().eq_ignore_ascii_case("List-Unsubscribe=One-Click");
    if let Some(url) = page.filter(|_| one_click) {
        return Some(Unsubscribe::OneClick { url: url.to_string() });
    }
    let mail = urls.iter().filter(|u| u.scheme() == "mailto").find_map(mail);
    let page = page.or_else(|| urls.iter().find(|u| u.scheme() == "http" && is_public(u)));
    mail.or_else(|| page.map(|u| Unsubscribe::Page { url: u.to_string() }))
}

/// Nobody's newsletter should make the phone talk to devices at home.
fn is_public(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.');
            name.contains('.') && ![".local", ".localhost", ".internal", ".home.arpa", ".lan"].iter().any(|end| name.ends_with(end))
        }
        _ => false,
    }
}

fn decode(text: &str) -> String {
    // `+` is a plus sign here, unlike in web forms.
    let pair = format!("x={}", text.replace('+', "%2B"));
    url::form_urlencoded::parse(pair.as_bytes()).next().map(|(_, value)| value.into_owned()).unwrap_or_default()
}

/// Only to one address, and never copies to others.
fn mail(url: &Url) -> Option<Unsubscribe> {
    let to = decode(url.path());
    if !crate::parse_addresses(&to).is_ok_and(|a| a.len() == 1) {
        return None;
    }
    let field = |name: &str| {
        let mut fields = url.query().unwrap_or_default().split('&').filter_map(|f| f.split_once('='));
        fields.find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| decode(value)).filter(|value| !value.trim().is_empty())
    };
    Some(Unsubscribe::Mail {
        to,
        subject: field("subject").unwrap_or_else(|| "unsubscribe".into()),
        body: field("body").unwrap_or_default(),
    })
}

pub(crate) fn one_click(url: &str) -> Result<()> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .http_status_as_error(false)
        .max_redirects(0) // the standard allows none
        .max_redirects_will_error(false)
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent("Hauspost")
        .build()
        .into();
    let request = agent.post(url).header("Content-Type", "application/x-www-form-urlencoded");
    let result = match request.send("List-Unsubscribe=One-Click") {
        Ok(answer) if answer.status().is_success() => Ok(()),
        Ok(answer) => Err(Error::Protocol(format!("the sender's server answered with {}", answer.status().as_u16()))),
        Err(e) => Err(Error::Offline(e.to_string())),
    };
    note!("unsubscribe with one request: {}", went(&result));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mail(to: &str, subject: &str, body: &str) -> Option<Unsubscribe> {
        Some(Unsubscribe::Mail { to: to.into(), subject: subject.into(), body: body.into() })
    }

    #[test]
    fn finds_the_easiest_way() {
        let one = "List-Unsubscribe=One-Click";
        let both = " <mailto:leave@list.example.org?subject=leave%20me+1>,\r\n <https://example.org/u?a=1&\r\n b=2>";
        assert_eq!(find(both, one), Some(Unsubscribe::OneClick { url: "https://example.org/u?a=1&b=2".into() }));
        assert_eq!(find(both, ""), mail("leave@list.example.org", "leave me+1", ""));
        assert_eq!(find("<mailto:a+b@example.org?body=stop%0Anow>", one), mail("a+b@example.org", "unsubscribe", "stop\nnow"));
        let page = |url: &str| Some(Unsubscribe::Page { url: url.into() });
        assert_eq!(find("<https://example.org/u>", " "), page("https://example.org/u"));
        assert_eq!(find("<http://example.org/u>", one), page("http://example.org/u"));
    }

    #[test]
    fn leaves_out_what_is_not_safe() {
        for list in [
            "", "https://example.org/u", "<javascript:alert(1)>", "<https://192.168.1.1/reset>", "<https://[::1]/>", "<https://router/>",
            "<https://nas.local./x>", "<mailto:a@example.org,b@example.org>", "<mailto:?to=a@example.org>", "<ftp://example.org/>", "<https://",
        ] {
            assert_eq!(find(list, "List-Unsubscribe=One-Click"), None, "{list}");
        }
        // Extra recipients in the address are ignored.
        assert_eq!(find("<mailto:a@example.org?cc=b@example.org&bcc=c@example.org>", ""), mail("a@example.org", "unsubscribe", ""));
    }
}
