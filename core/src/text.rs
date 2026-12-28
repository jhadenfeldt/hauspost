//! Reading addresses the user typed, and turning a message into text that can be quoted.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Address {
    pub name: String,
    pub email: String,
}

impl std::fmt::Display for Address {
    /// The form [`parse_addresses`] reads back.
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let name = self.name.replace(['"', '\\', '\r', '\n'], "");
        match name.trim() {
            "" => write!(f, "{}", self.email),
            name if name.contains([',', ';', '<', '>', '@', ':']) => write!(f, "\"{name}\" <{}>", self.email),
            name => write!(f, "{name} <{}>", self.email),
        }
    }
}

/// What the user searches for, in lower case. A message has to have all of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query {
    /// Anywhere in the message.
    pub words: Vec<String>,
    /// In the name or address of the sender. Several words belong together.
    pub from: Vec<String>,
}

impl Query {
    /// Reads `invoice from:nora@example.org`, and `from:"Nora Lindqvist"` for more than one word.
    pub fn parse(text: &str) -> Self {
        let mut query = Self::default();
        let mut rest = text.trim_start();
        while !rest.is_empty() {
            let sender = rest.get(..5).filter(|start| start.eq_ignore_ascii_case("from:")).map(|_| rest[5..].trim_start());
            let quoted = sender.and_then(|s| s.strip_prefix('"'));
            let (value, after) = match quoted {
                Some(s) => s.split_once('"').unwrap_or((s, "")),
                None => {
                    let s = sender.unwrap_or(rest);
                    s.split_at(s.find(char::is_whitespace).unwrap_or(s.len()))
                }
            };
            // Quotes, and brackets around a name, would mean something to some servers only.
            let odd: &[char] = if sender.is_some() { &['"', '\0', '(', ')', '{', '}', '<', '>'] } else { &['"', '\0'] };
            let value = value.replace(odd, "").split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
            if !value.is_empty() {
                if sender.is_some() { &mut query.from } else { &mut query.words }.push(value);
            }
            rest = after.trim_start();
        }
        query
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty() && self.from.is_empty()
    }
}

pub fn join(addresses: &[Address]) -> String {
    addresses.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
}

/// Reads `Nora <nora@example.org>, bob@example.org`. Fails with the part that is not an address.
pub fn parse_addresses(field: &str) -> Result<Vec<Address>, String> {
    let (mut parts, mut part, mut quoted) = (Vec::new(), String::new(), false);
    for c in field.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' | ';' | '\n' if !quoted => {
                parts.push(std::mem::take(&mut part));
                continue;
            }
            _ => {}
        }
        part.push(c);
    }
    parts.push(part);
    parts.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).map(|p| parse_address(p).ok_or(p.to_string())).collect()
}

fn parse_address(part: &str) -> Option<Address> {
    let (name, email) = match part.strip_suffix('>') {
        Some(rest) => rest.rsplit_once('<')?,
        None => ("", part),
    };
    let email = email.trim();
    let (user, domain) = email.rsplit_once('@')?;
    let bad = |c: char| c.is_whitespace() || c.is_control() || "<>\"(),;:".contains(c);
    if user.is_empty() || domain.is_empty() || email.contains(bad) || user.contains('@') || domain.starts_with('.') || domain.ends_with('.') {
        return None;
    }
    Some(Address { name: name.trim().trim_matches('"').trim().to_string(), email: email.to_string() })
}

/// `Re: ` in front, unless there is one already. Outlook writes `AW:` in German.
pub fn reply_subject(subject: &str) -> String {
    let start = subject.trim_start().to_lowercase();
    if start.starts_with("re:") || start.starts_with("aw:") { subject.trim().into() } else { format!("Re: {}", subject.trim()) }
}

/// `Fwd: ` in front, unless there is one already. Outlook writes `FW:`, or `WG:` in German.
pub fn forward_subject(subject: &str) -> String {
    let start = subject.trim_start().to_lowercase();
    if ["fwd:", "fw:", "wg:"].iter().any(|f| start.starts_with(f)) { subject.trim().into() } else { format!("Fwd: {}", subject.trim()) }
}

/// A forwarded message as it is sent: what was written, then the other message as it was.
pub fn with_forwarded(body: &str, intro: &str, text: &str) -> String {
    let parts = [body.trim_end(), intro, text].into_iter().filter(|p| !p.is_empty());
    parts.collect::<Vec<_>>().join("\n\n") + "\n"
}

/// The message as it is sent: what was written, then the quoted message.
pub fn with_quote(body: &str, intro: &str, quote: &str) -> String {
    let body = body.trim_end();
    if quote.is_empty() {
        return format!("{body}\n");
    }
    let lines = quote.lines().map(|l| match l {
        "" => ">".to_string(),
        l if l.starts_with('>') => format!(">{l}"),
        l => format!("> {l}"),
    });
    format!("{body}\n\n{intro}\n{}\n", lines.collect::<Vec<_>>().join("\n"))
}

/// The readable text of an HTML message, for quoting.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        push_words(&mut out, &rest[..at]);
        rest = &rest[at..];
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map_or("", |end| &rest[end + 3..]);
            continue;
        }
        let Some(end) = rest.find('>') else { return finish(&out) };
        let tag = rest[1..end].trim_end_matches('/');
        let name = tag.split(|c: char| c.is_whitespace()).next().unwrap_or_default().to_ascii_lowercase();
        rest = &rest[end + 1..];
        match name.as_str() {
            "head" | "style" | "script" | "title" => {
                // Bytes, because lower case can have another length in some languages.
                let close = format!("</{name}");
                let found = rest.as_bytes().windows(close.len()).position(|w| w.eq_ignore_ascii_case(close.as_bytes()));
                rest = found.map_or("", |at| &rest[at..]);
            }
            "br" | "/div" | "/tr" | "/li" | "/h1" | "/h2" | "/h3" | "/h4" | "/ul" | "/ol" | "/blockquote" => out.push('\n'),
            "/p" | "/table" => out.push_str("\n\n"),
            "li" => out.push_str("- "),
            "/td" | "/th" => out.push(' '),
            _ => {}
        }
    }
    push_words(&mut out, rest);
    finish(&out)
}

/// Adds text the way a browser shows it: any run of white space is one space.
fn push_words(out: &mut String, text: &str) {
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c.is_ascii_whitespace() {
            if !out.is_empty() && !out.ends_with([' ', '\n']) {
                out.push(' ');
            }
            rest = &rest[1..];
        } else if let Some((c, length)) = entity(rest) {
            out.push(c);
            rest = &rest[length..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
}

pub(crate) fn entity(text: &str) -> Option<(char, usize)> {
    let end = text.strip_prefix('&')?.bytes().take(10).position(|b| b == b';')?;
    let name = &text[1..=end];
    let c = match name {
        "amp" => '&', "lt" => '<', "gt" => '>', "quot" => '"', "apos" => '\'', "nbsp" => ' ',
        "auml" => 'ä', "ouml" => 'ö', "uuml" => 'ü', "Auml" => 'Ä', "Ouml" => 'Ö', "Uuml" => 'Ü', "szlig" => 'ß',
        "eacute" => 'é', "egrave" => 'è', "agrave" => 'à', "ccedil" => 'ç', "euro" => '€', "copy" => '©', "reg" => '®',
        "ndash" => '–', "mdash" => '—', "hellip" => '…', "bull" => '•', "middot" => '·', "laquo" => '«', "raquo" => '»',
        "lsquo" => '‘', "rsquo" => '’', "sbquo" => '‚', "ldquo" => '“', "rdquo" => '”', "bdquo" => '„',
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code).filter(|c| !c.is_control())?
        }
    };
    Some((c, end + 2))
}

fn finish(text: &str) -> String {
    let mut lines: Vec<&str> = Vec::new();
    for line in text.lines().map(str::trim) {
        if !line.is_empty() || lines.last().is_some_and(|l| !l.is_empty()) {
            lines.push(line);
        }
    }
    lines.join("\n").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_addresses_people_type() {
        let got = parse_addresses("Nora <nora@example.org>, bob@example.org; \"Rey, Tomás\" <t@x.example>,").unwrap();
        assert_eq!(got.iter().map(|a| a.email.as_str()).collect::<Vec<_>>(), ["nora@example.org", "bob@example.org", "t@x.example"]);
        assert_eq!(got[2].name, "Rey, Tomás");
        assert_eq!(parse_addresses(&join(&got)).unwrap(), got);
        assert_eq!(parse_addresses(" ").unwrap(), []);
        for bad in ["nora", "nora@", "@example.org", "a b@example.org", "Nora <nora>", "a@b@c.org", "nora@example.org.", "a@b.c\r\nBcc:x@y.z"] {
            assert!(parse_addresses(bad).is_err(), "{bad:?}");
        }
        assert_eq!(parse_addresses("a@b.org, Nora"), Err("Nora".into()));
    }

    #[test]
    fn quotes() {
        assert_eq!(with_quote("Yes\n\n", "Nora wrote:", "Hi\n\n> old"), "Yes\n\nNora wrote:\n> Hi\n>\n>> old\n");
        assert_eq!(with_quote("Yes", "", ""), "Yes\n");
        assert_eq!(with_forwarded("See\n", "From: Nora", "Hi\n\n> old"), "See\n\nFrom: Nora\n\nHi\n\n> old\n");
        assert_eq!([with_forwarded("", "From: Nora", ""), with_forwarded("See", "", "")], ["From: Nora\n", "See\n"]);
        assert_eq!([forward_subject("Re: Keys"), forward_subject("WG: Keys"), forward_subject("Fwd: Keys")], ["Fwd: Re: Keys", "WG: Keys", "Fwd: Keys"]);
        assert_eq!([reply_subject("Keys"), reply_subject("RE: Keys"), reply_subject("AW: Keys")], ["Re: Keys", "RE: Keys", "AW: Keys"]);
    }

    #[test]
    fn html_becomes_text() {
        let html = "<html><HEAD><style>p{color:red}</style></HEAD><body><!-- <b>x --><p>Gr&uuml;&szlig;e  an\n <b>Nora</b> &amp; Per&#33;</p>\
                    <div>eins<br/>zwei</div><script>evil('</div>')</script><ul><li>a</li><li>b</li></ul>3 &lt; 4 & 5</body></html>";
        assert_eq!(html_to_text(html), "Grüße an Nora & Per!\n\neins\nzwei\n- a\n- b\n\n3 < 4 & 5");
        assert_eq!(html_to_text("İ<style>x"), "İ");
        assert_eq!(html_to_text("a <b"), "a");
    }

    #[test]
    fn reads_what_is_searched_for() {
        let read = |text: &str| { let q = Query::parse(text); (q.words.join("|"), q.from.join("|")) };
        let is = |words: &str, from: &str| (words.to_string(), from.to_string());
        assert_eq!(read(" Invoice  \"MAY "), is("invoice|may", ""));
        assert_eq!(read("invoice From:Nora@x.org may"), is("invoice|may", "nora@x.org"));
        assert_eq!(read("from: \"Nora  Ü\" from:(bob) x"), is("x", "nora ü|bob"));
        assert_eq!((read("from:"), read("from:\""), read("from:\"nora l")), (is("", ""), is("", ""), is("", "nora l")));
        assert_eq!(read("wherefrom:x äfrom: ü"), is("wherefrom:x|äfrom:|ü", ""));
    }
}
