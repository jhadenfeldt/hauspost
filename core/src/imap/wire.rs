//! The IMAP protocol: one connection, its commands, and reading the answers.

use super::Trust;
use crate::log::{self, note, went};
use crate::oauth::{self, Proof};
use crate::{Error, Result};
use base64::Engine as _;
use std::collections::HashSet;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use url::Url;

const CONNECT: Duration = Duration::from_secs(10);
const ANSWER: Duration = Duration::from_secs(60);
const MOST: usize = 64 * 1024 * 1024;

/// One value of an answer. Text is kept as bytes, because messages come in any encoding.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Nil,
    /// An atom, a quoted string or a literal.
    Text(Vec<u8>),
    List(Vec<Item>),
}

impl Item {
    pub fn text(&self) -> String {
        match self {
            Item::Text(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            _ => String::new(),
        }
    }

    pub fn bytes(&self) -> &[u8] {
        if let Item::Text(bytes) = self { bytes } else { &[] }
    }

    pub fn list(&self) -> &[Item] {
        if let Item::List(items) = self { items } else { &[] }
    }

    pub fn number(&self) -> Option<u64> {
        std::str::from_utf8(self.bytes()).ok()?.parse().ok()
    }

    pub fn is(&self, word: &str) -> bool {
        self.bytes().eq_ignore_ascii_case(word.as_bytes())
    }

    /// The value after `name` in a list of names and values.
    pub fn get(&self, name: &str) -> Option<&Item> {
        get(self.list(), name)
    }
}

pub fn get<'a>(items: &'a [Item], name: &str) -> Option<&'a Item> {
    items.as_chunks().0.iter().find(|[n, _]| n.is(name)).map(|[_, value]| value)
}

/// Everything the server said in answer to a command.
#[derive(Debug, Default)]
pub struct Answer {
    /// Lines starting with `*`, without the star.
    pub data: Vec<Vec<Item>>,
    /// The text after OK, of the last line and of `* OK` lines before it, such as `[COPYUID 1 2 3] Moved`.
    pub notes: Vec<String>,
}

impl Answer {
    /// What a `* n NAME (…)` line says, for each of them. FETCH answers look like this.
    pub fn fetched(&self) -> impl Iterator<Item = &Item> {
        self.data.iter().filter(|l| l.len() > 2 && (l[1].is("FETCH") || l[1].is("UIDFETCH"))).map(|l| &l[2])
    }

    /// The last message that was looked at, when the server stopped at its limit. It goes from
    /// the newest to the oldest (RFC 9738).
    pub fn stopped_at(&self) -> Option<u32> {
        self.code("MESSAGELIMIT").and_then(stopped_at)
    }

    /// Lines that start with this word, without it.
    pub fn lines<'a>(&'a self, word: &'a str) -> impl Iterator<Item = &'a [Item]> {
        self.data.iter().filter(move |l| l.first().is_some_and(|i| i.is(word))).map(|l| &l[1..])
    }

    pub fn code(&self, name: &str) -> Option<&str> {
        self.notes.iter().find_map(|n| {
            let inside = n.strip_prefix('[')?.split_once(']')?.0;
            let (word, rest) = inside.split_once(' ').unwrap_or((inside, ""));
            word.eq_ignore_ascii_case(name).then_some(rest)
        })
    }
}

enum Line {
    Data(Vec<Item>),
    Note(String),
    Ready,
    Done { tag: String, status: String, text: String },
}

trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

pub struct Connection {
    stream: BufReader<Box<dyn Stream>>,
    /// The same connection, for setting how long to wait.
    socket: TcpStream,
    tag: u32,
    abilities: HashSet<String>,
    /// Tells connections apart in the log.
    number: u32,
}

/// The second number of `[MESSAGELIMIT 1000 23221]`. Without it, nothing was done at all.
fn stopped_at(limits: &str) -> Option<u32> {
    limits.split_once(' ').and_then(|(_, last)| last.trim().parse().ok())
}

fn offline(e: impl std::fmt::Display) -> Error {
    Error::Offline(e.to_string())
}

/// Codes with which a server says that it might work later.
fn is_transient(text: &str) -> bool {
    let code = text.strip_prefix('[').and_then(|t| t.split([']', ' ']).next()).unwrap_or_default().to_ascii_uppercase();
    matches!(code.as_str(), "UNAVAILABLE" | "INUSE" | "LIMIT" | "SERVERBUG" | "THROTTLED")
        || ["too many simultaneous", "bandwidth limits"].iter().any(|t| text.to_ascii_lowercase().contains(t)) // Gmail
}

/// The host of an address, and whether it is this same machine.
pub fn host(url: &Url) -> Result<(&str, bool)> {
    let host = url.host_str().filter(|h| !h.is_empty()).ok_or_else(|| Error::ServerNotFound(url.to_string()))?;
    Ok((host.trim_matches(['[', ']']), matches!(host, "localhost" | "127.0.0.1" | "[::1]")))
}

fn reach(url: &Url, port: u16) -> Result<TcpStream> {
    let mut failure = offline("no address");
    for address in (host(url)?.0, url.port().unwrap_or(port)).to_socket_addrs().map_err(offline)? {
        match TcpStream::connect_timeout(&address, CONNECT) {
            Ok(socket) => {
                socket.set_nodelay(true).map_err(offline)?;
                socket.set_read_timeout(Some(CONNECT)).map_err(offline)?; // until it says hello
                socket.set_write_timeout(Some(ANSWER)).map_err(offline)?;
                return Ok(socket);
            }
            Err(e) => failure = offline(e),
        }
    }
    Err(failure)
}

fn encrypt(socket: TcpStream, name: &str, trust: &Trust) -> Result<Box<dyn Stream>> {
    let name = rustls::pki_types::ServerName::try_from(name.to_string()).map_err(offline)?;
    let session = rustls::ClientConnection::new(trust.tls()?, name).map_err(offline)?;
    Ok(Box::new(rustls::StreamOwned::new(session, socket)))
}

impl Connection {
    /// Connects without signing in. `imaps` is encrypted from the start, `imap+starttls` before
    /// anything is said, and plain `imap` is only for a server on this same machine.
    pub fn open(url: &Url, trust: &Trust) -> Result<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(1);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let start = Instant::now();
        let opened = Self::open_as(number, url, trust);
        let (scheme, host, port) = (url.scheme(), url.host_str().unwrap_or_default(), url.port());
        note!("imap {number}: connect {scheme} {host} {port:?}: {} ({} ms)", went(&opened), start.elapsed().as_millis());
        opened
    }

    fn open_as(number: u32, url: &Url, trust: &Trust) -> Result<Self> {
        let (host, local) = host(url)?;
        let secure = url.scheme() == "imaps";
        if !secure && url.scheme() != "imap+starttls" && !(url.scheme() == "imap" && local) {
            return Err(Error::Insecure(url.to_string()));
        }
        let socket = reach(url, if secure { 993 } else { 143 })?;
        let plain = socket.try_clone().map_err(offline)?;
        let stream = if secure { encrypt(plain, host, trust)? } else { Box::new(plain) };
        let mut c = Self { stream: BufReader::new(stream), socket, tag: 0, abilities: HashSet::new(), number };
        match c.line()? {
            Line::Note(text) => c.learn(&text),
            _ => return Err(Error::Protocol("this is not an IMAP server".into())),
        }
        if url.scheme() == "imap+starttls" {
            c.run("STARTTLS")?;
            // Anything already here was sent before encryption, so it may not be from the server.
            if !c.stream.buffer().is_empty() {
                return Err(Error::Protocol("unexpected data before encryption".into()));
            }
            c.stream = BufReader::new(encrypt(c.socket.try_clone().map_err(offline)?, host, trust)?);
            c.abilities.clear();
        }
        if c.abilities.is_empty() {
            c.ask_abilities()?;
        }
        c.socket.set_read_timeout(Some(ANSWER)).map_err(offline)?;
        Ok(c)
    }

    pub fn sign_in(&mut self, username: &str, proof: &Proof) -> Result<()> {
        let known = std::mem::take(&mut self.abilities);
        let password = match proof {
            Proof::Password(password) => password,
            Proof::Token(_) => "",
        };
        let answer = if let Proof::Token(token) = proof {
            self.run(&format!("AUTHENTICATE XOAUTH2 {}", oauth::xoauth2(username, token)))
        } else if known.contains("AUTH=PLAIN") {
            let secret = base64::engine::general_purpose::STANDARD.encode(format!("\0{username}\0{password}"));
            if known.contains("SASL-IR") {
                self.run(&format!("AUTHENTICATE PLAIN {secret}"))
            } else {
                self.run_with("AUTHENTICATE PLAIN", secret.as_bytes())
            }
        } else {
            self.run(&format!("LOGIN {} {}", quote(username)?, quote(password)?))
        };
        match answer {
            Ok(answer) => {
                answer.notes.iter().for_each(|n| self.learn(n));
                answer.lines("CAPABILITY").for_each(|l| self.abilities.extend(l.iter().map(|i| i.text().to_ascii_uppercase())));
            }
            Err(Error::Protocol(_)) => return Err(Error::AuthFailed),
            Err(e) => return Err(e),
        }
        if self.abilities.is_empty() {
            self.ask_abilities()?;
        }
        let mut abilities: Vec<_> = self.abilities.iter().map(String::as_str).collect();
        abilities.sort_unstable();
        note!("imap {}: signed in, can {}", self.number, abilities.join(" "));
        Ok(())
    }

    /// Servers can say what they support in a greeting: `[CAPABILITY IMAP4rev1 IDLE] Welcome`.
    fn learn(&mut self, note: &str) {
        if let Some(list) = note.strip_prefix("[CAPABILITY ").and_then(|t| t.split_once(']')) {
            self.abilities = list.0.split(' ').map(str::to_ascii_uppercase).collect();
        }
    }

    fn ask_abilities(&mut self) -> Result<()> {
        let answer = self.run("CAPABILITY")?;
        self.abilities = answer.lines("CAPABILITY").flatten().map(|i| i.text().to_ascii_uppercase()).collect();
        Ok(())
    }

    /// Yahoo hides all but the newest messages of a folder from apps that count them. It shows
    /// everything to those that only use the lasting numbers (RFC 9586), so this asks for that.
    pub fn only_lasting_numbers(&mut self) -> Result<bool> {
        let limited = self.abilities.iter().any(|a| a.starts_with("MESSAGELIMIT="));
        if !limited || !["ENABLE", "UIDONLY", "PARTIAL"].iter().all(|a| self.can(a)) {
            return Ok(false);
        }
        match self.run("ENABLE UIDONLY") {
            Ok(answer) => Ok(answer.lines("ENABLED").flatten().any(|i| i.is("UIDONLY"))),
            Err(Error::Protocol(_)) => Ok(false),
            Err(e) => Err(e),
        }
    }

    pub fn can(&self, ability: &str) -> bool {
        self.abilities.contains(ability)
    }

    /// Sends a command and reads the whole answer. A refusal is an `Error::Protocol`.
    pub fn run(&mut self, command: &str) -> Result<Answer> {
        self.logged(command, None)
    }

    /// Like `run`, with data that the server asks for once it has seen the command.
    pub fn run_with(&mut self, command: &str, data: &[u8]) -> Result<Answer> {
        self.logged(command, Some(data))
    }

    fn logged(&mut self, command: &str, data: Option<&[u8]>) -> Result<Answer> {
        let start = Instant::now();
        let answer = self.send(command).and_then(|()| self.finish(data));
        let lines = answer.as_ref().map(|a| a.data.len()).unwrap_or_default();
        note!("imap {}: {}: {}, {lines} lines ({} ms)", self.number, log::imap(command), went(&answer), start.elapsed().as_millis());
        answer
    }

    fn send(&mut self, command: &str) -> Result<()> {
        self.tag += 1;
        self.write(format!("h{} {command}\r\n", self.tag).as_bytes())
    }

    fn write(&mut self, data: &[u8]) -> Result<()> {
        let stream = self.stream.get_mut();
        stream.write_all(data).and_then(|()| stream.flush()).map_err(offline)
    }

    fn finish(&mut self, mut data: Option<&[u8]>) -> Result<Answer> {
        let mut answer = Answer::default();
        let mut size = 0;
        loop {
            match self.line()? {
                Line::Data(items) => {
                    size += items.len();
                    if size > MOST / 16 {
                        return Err(offline("the answer does not end"));
                    }
                    answer.data.push(items);
                }
                Line::Note(text) => answer.notes.push(text),
                Line::Ready => match data.take() {
                    Some(data) => {
                        self.write(data)?;
                        self.write(b"\r\n")?;
                    }
                    None => self.write(b"\r\n")?, // it says why it refuses once it gets an empty line
                },
                Line::Done { tag, status, text } if tag == format!("h{}", self.tag) => {
                    return match status.as_str() {
                        "OK" => {
                            answer.notes.push(text);
                            Ok(answer)
                        }
                        // Yahoo calls it a failure when there is more, but what it sent is good.
                        "NO" if text.strip_prefix("[MESSAGELIMIT ").and_then(|t| stopped_at(t.split(']').next()?)).is_some() => {
                            answer.notes.push(text);
                            Ok(answer)
                        }
                        _ if is_transient(&text) => Err(Error::Offline(text)),
                        _ => Err(Error::Protocol(text)),
                    };
                }
                Line::Done { .. } => {} // of an earlier command
            }
        }
    }

    /// Waits until the server reports a change in the selected mailbox, or for `most`.
    pub fn idle(&mut self, most: Duration) -> Result<bool> {
        self.send("IDLE")?;
        let mut changed = false;
        loop {
            match self.line()? {
                Line::Ready => break,
                Line::Data(items) => changed |= is_change(&items),
                Line::Note(_) => {}
                Line::Done { text, .. } => return Err(Error::Protocol(text)),
            }
        }
        if !changed {
            self.socket.set_read_timeout(Some(most)).map_err(offline)?;
            loop {
                // Looks without taking anything, so that a line is not lost when time runs out.
                match self.stream.fill_buf() {
                    Ok([]) => return Err(offline("the server closed the connection")),
                    Ok(_) => {}
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => break,
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e) => return Err(offline(e)),
                }
                // Some servers say "* OK Still here" now and then.
                match self.line()? {
                    Line::Data(items) if is_change(&items) => {
                        changed = true;
                        break;
                    }
                    Line::Done { text, .. } => return Err(offline(text)),
                    _ => {}
                }
            }
        }
        // A dead connection does not answer this.
        self.socket.set_read_timeout(Some(Duration::from_secs(30))).map_err(offline)?;
        self.write(b"DONE\r\n")?;
        let answer = self.finish(None)?;
        Ok(changed || answer.data.iter().any(|l| is_change(l)))
    }

    /// Asks for changes in the selected mailbox, for servers that cannot report them.
    pub fn poll(&mut self) -> Result<bool> {
        Ok(self.run("NOOP")?.data.iter().any(|l| is_change(l)))
    }

    /// Whether the connection still works after not being used for a while.
    pub fn is_alive(&mut self) -> bool {
        let quick = |c: &Self, time| c.socket.set_read_timeout(Some(time)).is_ok();
        quick(self, Duration::from_secs(5)) && self.run("NOOP").is_ok() && quick(self, ANSWER)
    }

    /// Reads one line, along with the literals in it.
    fn line(&mut self) -> Result<Line> {
        let mut line = Vec::new();
        loop {
            let left = (MOST - line.len()) as u64;
            if self.stream.by_ref().take(left).read_until(b'\n', &mut line).map_err(offline)? == 0 {
                return Err(offline("the server closed the connection"));
            }
            let Some(length) = literal_length(&line) else { break };
            if length > MOST - line.len() {
                return Err(offline("the answer is too long"));
            }
            let start = line.len();
            self.stream.by_ref().take(length as u64).read_to_end(&mut line).map_err(offline)?;
            if line.len() - start < length {
                return Err(offline("the server closed the connection"));
            }
        }
        if !line.ends_with(b"\n") {
            return Err(offline("the answer was cut off"));
        }
        read_line(&line)
    }
}

fn is_change(line: &[Item]) -> bool {
    line.get(1).is_some_and(|i| ["EXISTS", "EXPUNGE", "FETCH", "UIDFETCH"].iter().any(|w| i.is(w))) || line.first().is_some_and(|i| i.is("VANISHED"))
}

/// The number in `{123}` at the end of a line, which says that so many bytes follow.
fn literal_length(line: &[u8]) -> Option<usize> {
    let line = line.strip_suffix(b"\r\n")?.strip_suffix(b"}")?;
    let start = line.iter().rposition(|b| *b == b'{')?;
    std::str::from_utf8(&line[start + 1..]).ok()?.trim_end_matches('+').parse().ok()
}

fn read_line(line: &[u8]) -> Result<Line> {
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_string();
    let end = line.iter().position(|b| b.is_ascii_whitespace()).unwrap_or(line.len());
    let (tag, rest) = (&line[..end], line[end..].strip_prefix(b" ").unwrap_or_default());
    if tag == b"+" {
        return Ok(Line::Ready);
    }
    let end = rest.iter().position(|b| b.is_ascii_whitespace()).unwrap_or(rest.len());
    let status = text(&rest[..end]).to_ascii_uppercase();
    let is_status = matches!(status.as_str(), "OK" | "NO" | "BAD" | "BYE" | "PREAUTH");
    match (tag, is_status) {
        (b"*", true) if status == "BYE" => Err(offline(text(&rest[end..]))),
        (b"*", true) => Ok(Line::Note(text(&rest[end..]))),
        (b"*", false) => Ok(Line::Data(Parser { data: rest, at: 0 }.items(0))),
        (tag, true) => Ok(Line::Done { tag: text(tag), status, text: text(&rest[end..]) }),
        // Whatever this is, the connection cannot be used after it.
        _ => Err(offline(format!("unexpected: {}", text(line).chars().take(80).collect::<String>()))),
    }
}

/// Reads whatever servers write, right or wrong. What is missing turns up as absent values.
struct Parser<'a> {
    data: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn items(&mut self, depth: usize) -> Vec<Item> {
        let mut items = Vec::new();
        while let Some(&b) = self.data.get(self.at) {
            match b {
                b' ' | b'\r' | b'\n' | b'\t' => self.at += 1,
                b')' => {
                    self.at += 1;
                    if depth > 0 {
                        break;
                    }
                }
                b'(' => {
                    self.at += 1;
                    // Nobody nests this deep, except to exhaust the memory of the reader.
                    if depth > 100 {
                        break;
                    }
                    items.push(Item::List(self.items(depth + 1)));
                }
                b'"' => items.push(Item::Text(self.quoted())),
                _ => items.push(self.atom()),
            }
        }
        items
    }

    fn quoted(&mut self) -> Vec<u8> {
        let mut text = Vec::new();
        self.at += 1;
        while let Some(&b) = self.data.get(self.at) {
            self.at += 1;
            match b {
                b'"' => break,
                b'\\' => {
                    text.extend(self.data.get(self.at));
                    self.at += 1;
                }
                _ => text.push(b),
            }
        }
        text
    }

    fn atom(&mut self) -> Item {
        let rest = &self.data[self.at..];
        // A literal, `{5}` and a new line, or `~{5}` for binary data.
        if let Some(end) = rest.iter().position(|b| *b == b'\n')
            && (rest.starts_with(b"{") || rest.starts_with(b"~{"))
            && let Some(length) = literal_length(&rest[..=end])
        {
            let start = end + 1;
            let stop = (start + length).min(rest.len());
            self.at += stop;
            return Item::Text(rest[start..stop].to_vec());
        }
        // Names can hold a list, like BODY[HEADER.FIELDS (FROM TO)].
        let mut inside = false;
        let end = rest.iter().position(|b| {
            match b {
                b'[' => inside = true,
                b']' => inside = false,
                _ => {}
            }
            matches!(b, b'\r' | b'\n') || (!inside && matches!(b, b' ' | b'(' | b')' | b'"'))
        });
        let end = end.unwrap_or(rest.len());
        self.at += end;
        let atom = &rest[..end];
        if atom.eq_ignore_ascii_case(b"NIL") { Item::Nil } else { Item::Text(atom.to_vec()) }
    }
}

#[cfg(test)]
pub fn items(data: &[u8]) -> Vec<Item> {
    Parser { data, at: 0 }.items(0)
}

/// Writes text as a quoted string, which must be a single line.
pub fn quote(text: &str) -> Result<String> {
    if text.contains(['\r', '\n', '\0']) {
        return Err(Error::Protocol("this text cannot be sent to the server".into()));
    }
    Ok(format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"")))
}

/// Writes numbers as sets like `1:3,7`, each short enough for one command.
pub fn sets(uids: &[u32]) -> Vec<String> {
    let mut uids = uids.to_vec();
    uids.sort_unstable();
    uids.dedup();
    let mut sets = vec![String::new()];
    for run in uids.chunk_by(|a, b| a + 1 == *b) {
        let (first, last) = (run[0], run[run.len() - 1]);
        let run = if first == last { first.to_string() } else { format!("{first}:{last}") };
        if sets.last().is_some_and(|s| s.len() > 4000) {
            sets.push(String::new());
        }
        let set = sets.last_mut().expect("there is always one");
        if !set.is_empty() {
            set.push(',');
        }
        set.push_str(&run);
    }
    sets.retain(|s| !s.is_empty());
    sets
}

/// Reads a set in the order it was written.
pub fn numbers(set: &str) -> Vec<u32> {
    let mut all = Vec::new();
    for run in set.split(',') {
        let (first, last) = run.split_once(':').unwrap_or((run, run));
        if let (Ok(first), Ok(last)) = (first.parse::<u32>(), last.parse::<u32>())
            && last.saturating_sub(first) < 100_000
        {
            all.extend(first..=last);
        }
    }
    all
}

pub fn tls_config(extra: &[Vec<u8>]) -> Result<Arc<rustls::ClientConfig>> {
    let mut roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    for certificate in extra {
        roots.add(certificate.clone().into()).map_err(offline)?;
    }
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().map_err(offline)?;
    Ok(Arc::new(config.with_root_certificates(roots).with_no_client_auth()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(line: &[u8]) -> Vec<Item> {
        match read_line(line) {
            Ok(Line::Data(items)) => items,
            _ => panic!("not data"),
        }
    }

    #[test]
    fn reads_answers() {
        let line = data(b"* 12 FETCH (UID 7 FLAGS (\\Seen $Junk) X-GM-LABELS (\\Inbox \"\\\\Sent\" \"a \\\"b\\\"\") BODY[HEADER.FIELDS (FROM TO)]<0> {5}\r\na)\r\nb X NIL)\r\n");
        assert_eq!((line[0].number(), line[1].text()), (Some(12), "FETCH".into()));
        let got = &line[2];
        assert_eq!(got.get("uid").unwrap().number(), Some(7));
        assert!(got.get("FLAGS").unwrap().list().iter().any(|f| f.is("\\seen")));
        let labels: Vec<_> = got.get("X-GM-LABELS").unwrap().list().iter().map(Item::text).collect();
        assert_eq!(labels, ["\\Inbox", "\\Sent", "a \"b\""]);
        assert_eq!(got.get("BODY[HEADER.FIELDS (FROM TO)]<0>").unwrap().bytes(), b"a)\r\nb");
        assert_eq!(got.get("X"), Some(&Item::Nil));
        // Nonsense must not hang or panic.
        for bad in [&b"* ))) ((("[..], b"* \"abc", b"* {99}\r\nab", b"*", b"* a[b", b"* \"\\"] {
            let _ = read_line(bad);
        }
        data(&[b"* ".to_vec(), vec![b'('; 100_000]].concat());
    }

    #[test]
    fn writes_and_reads_sets() {
        assert_eq!(sets(&[7, 1, 2, 3, 3]), ["1:3,7"]);
        assert!(sets(&[]).is_empty());
        assert_eq!(numbers("4:6,2"), [4, 5, 6, 2]);
        assert_eq!(numbers("1:4294967295"), [0_u32; 0]);
        let many: Vec<u32> = (0..9000).map(|n| n * 2).collect();
        assert_eq!(sets(&many).iter().flat_map(|s| numbers(s)).collect::<Vec<_>>(), many);
        assert_eq!(quote("a\"b\\").unwrap(), r#""a\"b\\""#);
        assert!(quote("a\r\nb DELETE INBOX").is_err());
    }
}
