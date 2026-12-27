//! Which parts a message has, and what its text says.

use super::wire::Item;
use crate::text::Address;
use mail_parser::{AddressList, MessageParser, preview_html, preview_text};

const PREVIEW: usize = 256;

/// One part of a message that is not made of other parts.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Part {
    /// Its number for IMAP, such as `1.2`.
    pub section: String,
    /// Such as `text/plain`.
    pub kind: String,
    charset: String,
    encoding: String,
    pub attached: bool,
}

/// Reads a BODYSTRUCTURE.
pub fn parts(structure: &Item) -> Vec<Part> {
    let mut parts = Vec::new();
    // A message with a single part numbers it 1, the same as the first one of several.
    if structure.list().first().is_some_and(|i| matches!(i, Item::List(_))) {
        walk(structure, "", &mut parts);
    } else {
        parts.push(part(structure, "1".into()));
    }
    parts
}

fn walk(item: &Item, prefix: &str, parts: &mut Vec<Part>) {
    for (i, child) in item.list().iter().take_while(|i| matches!(i, Item::List(_))).enumerate() {
        let section = format!("{prefix}{}", i + 1);
        if child.list().first().is_some_and(|i| matches!(i, Item::List(_))) {
            walk(child, &format!("{section}."), parts);
        } else {
            parts.push(part(child, section));
        }
    }
}

fn part(item: &Item, section: String) -> Part {
    let field = |i: usize| item.list().get(i).unwrap_or(&Item::Nil);
    let kind = format!("{}/{}", field(0).text(), field(1).text()).to_ascii_lowercase();
    let disposition = field(match kind.as_str() {
        "message/rfc822" => 11,
        k if k.starts_with("text/") => 9,
        _ => 8,
    });
    let disposition = disposition.list().first().map(|d| d.text().to_ascii_lowercase()).unwrap_or_default();
    let attached = match disposition.as_str() {
        "attachment" => true,
        // A picture that the text shows has an id. Some apps send every file as `inline`.
        _ => !kind.starts_with("text/") && *field(3) == Item::Nil,
    };
    let charset = field(2).get("CHARSET").map(Item::text).unwrap_or_default();
    Part { section, kind, charset, encoding: field(5).text(), attached }
}

/// The part to take the preview from, and whether it is HTML.
pub fn preview_part(parts: &[Part]) -> Option<&Part> {
    let find = |kind: &str| parts.iter().find(|p| p.kind == kind && !p.attached);
    find("text/plain").or_else(|| find("text/html"))
}

impl Part {
    pub fn is_html(&self) -> bool {
        self.kind == "text/html"
    }

    /// Decodes this part, or the beginning of it.
    pub fn read(&self, data: &[u8]) -> String {
        let plain = |s: &str| s.chars().filter(|c| c.is_ascii_graphic() && *c != '"').collect::<String>();
        let (charset, encoding) = (plain(&self.charset), plain(&self.encoding));
        let charset = if charset.is_empty() { charset } else { format!("; charset=\"{charset}\"") };
        let head = format!("Content-Type: {}{charset}\r\nContent-Transfer-Encoding: {encoding}\r\n\r\n", self.kind);
        let message = [head.as_bytes(), data].concat();
        let message = MessageParser::default().parse(&message);
        let text = message.as_ref().and_then(|m| {
            let part = m.root_part();
            // Without its own statement about the encoding, which is no longer true.
            if self.is_html() { part.html_utf8() } else { part.text() }
        });
        text.unwrap_or_default().into_owned()
    }

    pub fn preview(&self, data: &[u8]) -> String {
        let text = self.read(data);
        let text = if self.is_html() { preview_html(&text, PREVIEW) } else { preview_text(text.trim_start(), PREVIEW).into_owned() };
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

pub fn addresses(list: Option<AddressList>) -> Vec<Address> {
    let mailboxes = list.iter().flat_map(|l| l.mailboxes());
    mailboxes
        .map(|m| Address { name: m.name().unwrap_or_default().into(), email: m.address().unwrap_or_default().into() })
        .filter(|a| !a.email.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imap::wire::items;

    #[test]
    fn finds_the_parts() {
        let one = items(b"(\"TEXT\" \"PLAIN\" (\"CHARSET\" \"utf-8\") NIL NIL \"7BIT\" 12 1 NIL NIL NIL NIL)");
        let one = parts(&one[0]);
        assert_eq!((one[0].section.as_str(), one[0].kind.as_str(), one[0].attached), ("1", "text/plain", false));

        let all = items(
            b"(((\"text\" \"plain\" (\"charset\" \"iso-8859-1\") NIL NIL \"quoted-printable\" 9 1 NIL NIL NIL)\
               ((\"text\" \"html\" NIL NIL NIL \"base64\" 90 2 NIL NIL NIL)(\"image\" \"png\" NIL \"<a@b>\" NIL \"base64\" 9 NIL NIL NIL) \"related\") \
               \"alternative\" (\"boundary\" \"x\") NIL NIL)\
              (\"application\" \"pdf\" (\"name\" \"a.pdf\") NIL NIL \"base64\" 900 NIL (\"attachment\" (\"filename\" \"a.pdf\")) NIL)\
              (\"text\" \"plain\" NIL NIL NIL \"7bit\" 9 1 NIL (\"ATTACHMENT\" NIL) NIL) \"mixed\" NIL NIL NIL)",
        );
        let all = parts(&all[0]);
        let shown: Vec<_> = all.iter().map(|p| (p.section.as_str(), p.kind.as_str(), p.attached)).collect();
        assert_eq!(shown, [
            ("1.1", "text/plain", false),
            ("1.2.1", "text/html", false),
            ("1.2.2", "image/png", false),
            ("2", "application/pdf", true),
            ("3", "text/plain", true),
        ]);
        assert_eq!(all[0].read(b"Gr=FC=DFe"), "Grüße");
        assert_eq!(preview_part(&all).unwrap().section, "1.1");
        assert_eq!(preview_part(&all[1..]).unwrap().section, "1.2.1");
        assert!(parts(&Item::Nil)[0].kind == "/"); // nonsense from a server
    }

    #[test]
    fn reads_the_beginning_of_a_part() {
        let part = |kind: &str, encoding: &str| Part {
            section: "1".into(), kind: kind.into(), charset: "utf-8".into(), encoding: encoding.into(), attached: false,
        };
        // "Hallo Größe" and more, cut off in the middle.
        assert!(part("text/plain", "BASE64").read(b"SGFsbG8gR3LDtsOfZSB1b\r\nmQ").starts_with("Hallo Größe un"));
        assert_eq!(part("text/plain", "7bit").preview(b"\r\n Hi\r\n\r\n  there"), "Hi there");
        assert_eq!(part("text/html", "8bit").preview("<style>p{}</style><p>Schöne <b>Fei".as_bytes()), "Schöne Fei");
    }
}
