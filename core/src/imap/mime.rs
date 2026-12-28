//! Which parts a message has, and what its text says.

use super::wire::Item;
use crate::backend::Attachment;
use crate::text::Address;
use mail_parser::{AddressList, Encoding, MessageParser, preview_html, preview_text};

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
    pub name: String,
    /// As it is sent, which is more than its content.
    size: u64,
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
    let full = field(match kind.as_str() {
        "message/rfc822" => 11,
        k if k.starts_with("text/") => 9,
        _ => 8,
    });
    let disposition = full.list().first().map(|d| d.text().to_ascii_lowercase()).unwrap_or_default();
    let attached = match disposition.as_str() {
        "attachment" => true,
        // Not to be read, and often without a disposition.
        _ if kind == "text/calendar" => true,
        // A picture that the text shows has an id. Some programs call everything inline.
        _ => !kind.starts_with("text/") && *field(3) == Item::Nil,
    };
    let charset = field(2).get("CHARSET").map(Item::text).unwrap_or_default();
    let name = name(full.list().get(1).unwrap_or(&Item::Nil), "filename").or_else(|| name(field(2), "name"));
    let size = field(6).number().unwrap_or(0);
    Part { section, kind, charset, encoding: field(5).text(), attached, name: name.unwrap_or_default(), size }
}

/// The name of a file. It can be encoded, and even split, in ways that the mail parser knows.
fn name(parameters: &Item, key: &str) -> Option<String> {
    let mut header = String::from("Content-Disposition: attachment");
    let mut found = false;
    for [name, value] in parameters.list().as_chunks().0 {
        let (name, value) = (name.text().to_ascii_lowercase(), String::from_utf8_lossy(value.bytes()).replace(['\r', '\n'], " "));
        let Some(rest) = name.strip_prefix(key).filter(|rest| rest.is_empty() || rest.starts_with('*')) else { continue };
        found = true;
        if rest.ends_with('*') {
            header += &format!("; filename{rest}={}", value.replace([';', '"', ' '], ""));
        } else {
            header += &format!("; filename{rest}=\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""));
        }
    }
    if !found {
        return None;
    }
    let message = MessageParser::default().parse(format!("{header}\r\n\r\n").as_bytes())?.into_owned();
    message.content_disposition()?.attribute("filename").map(Into::into).filter(|n: &String| !n.is_empty())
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

    /// As it is sent.
    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn attachment(&self) -> Attachment {
        // Base64 takes four letters for three bytes, and a new line now and then.
        let size = if self.encoding.eq_ignore_ascii_case("base64") { self.size * 73 / 100 } else { self.size };
        Attachment { place: format!("{} {}", self.section, self.encoding), name: self.name.clone(), kind: self.kind.clone(), size }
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

/// Decodes a file that is encoded for mail.
pub fn decode(encoding: &str, data: &[u8]) -> Vec<u8> {
    match encoding.trim().to_ascii_lowercase().as_str() {
        "base64" => Encoding::Base64,
        "quoted-printable" => Encoding::QuotedPrintable,
        _ => Encoding::None,
    }
    .decode(data)
    .into_owned()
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
    fn finds_names_and_decodes_files() {
        let named = |kind: &str, more: &str| {
            let item = format!("(\"application\" \"pdf\" ({kind}) NIL NIL \"base64\" 1000 NIL {more} NIL)");
            parts(&items(item.as_bytes())[0]).remove(0)
        };
        assert_eq!(named("\"NAME\" \"b.pdf\"", "(\"attachment\" (\"FILENAME\" \"a b;.pdf\"))").name, "a b;.pdf");
        assert_eq!(named("\"name\" \"=?UTF-8?Q?Gr=C3=BC=C3=9Fe.pdf?=\"", "NIL").name, "Grüße.pdf");
        assert_eq!(named("\"x\" \"y\"", "(\"attachment\" (\"filename*\" \"UTF-8''Gr%C3%BC%C3%9Fe%20an.pdf\"))").name, "Grüße an.pdf");
        assert_eq!(named("\"x\" \"y\"", "(\"attachment\" (\"filename*0*\" \"UTF-8''Gr%C3%BC\" \"filename*1*\" \"%C3%9Fe.pdf\"))").name, "Grüße.pdf");
        assert_eq!(named("\"x\" \"y\"", "NIL").name, "");
        assert!(named("\"x\" \"y\"", "(\"inline\" (\"filename\" \"a.pdf\"))").attached);
        assert_eq!(named("\"x\" \"y\"", "NIL").attachment().size, 730);
        assert_eq!(decode("BASE64", b"AAEC\r\n/w0K\r\n"), [0, 1, 2, 255, 13, 10]);
        assert_eq!(decode("quoted-printable", b"Gr=C3=BC=\r\n!"), "Grü!".as_bytes());
        assert_eq!(decode("7bit", b"a\r\n\r\nb\r\n"), b"a\r\n\r\nb\r\n");
    }

    #[test]
    fn reads_the_beginning_of_a_part() {
        let part = |kind: &str, encoding: &str| Part {
            section: "1".into(), kind: kind.into(), charset: "utf-8".into(), encoding: encoding.into(), attached: false, name: String::new(), size: 0,
        };
        // "Hallo Größe" and more, cut off in the middle.
        assert!(part("text/plain", "BASE64").read(b"SGFsbG8gR3LDtsOfZSB1b\r\nmQ").starts_with("Hallo Größe un"));
        assert_eq!(part("text/plain", "7bit").preview(b"\r\n Hi\r\n\r\n  there"), "Hi there");
        assert_eq!(part("text/html", "8bit").preview("<style>p{}</style><p>Schöne <b>Fei".as_bytes()), "Schöne Fei");
    }
}
