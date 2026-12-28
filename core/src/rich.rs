//! Text with simple formatting: what the user can write, and how it becomes HTML and is read back.
//!
//! The text itself is plain. Styles are kept next to it as ranges, and lists are lines that begin with `• ` or `1. `, so
//! that the text also makes sense alone. It is sent that way too, for programs that show no HTML.

use crate::text::entity;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    /// To this address: http, https or mailto.
    Link(String),
    Bold,
    Italic,
    Underline,
    Strike,
}

/// A part of a text. Positions count UTF-16 units, as Android and Apple do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub style: Style,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Rich {
    pub text: String,
    pub spans: Vec<Span>,
    /// Nothing was left out. Otherwise there was more to see than this can say, such as colors or tables.
    pub complete: bool,
}

const BULLET: &str = "• ";

pub(crate) fn length(text: &str) -> u32 {
    text.chars().map(|c| c.len_utf16() as u32).sum()
}

pub(crate) fn is_safe(link: &str) -> bool {
    ["http://", "https://", "mailto:"].iter().any(|s| link.get(..s.len()).is_some_and(|start| start.eq_ignore_ascii_case(s)))
}

/// Puts the ranges in order, joins those that belong together, and drops what is empty or lies outside of the text.
pub(crate) fn tidy(text: &str, spans: &[Span]) -> Vec<Span> {
    if spans.is_empty() {
        return Vec::new();
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut sorted: Vec<Span> = spans.iter().map(|s| Span { end: s.end.min(units.len() as u32), ..s.clone() }).filter(|s| s.start < s.end).collect();
    sorted.retain(|s| !matches!(&s.style, Style::Link(to) if !is_safe(to)));
    sorted.sort_by(|a, b| (&a.style, a.start).cmp(&(&b.style, b.start)));
    let mut tidy: Vec<Span> = Vec::new();
    for span in sorted {
        match tidy.last_mut() {
            Some(last) if last.style == span.style
                && (last.end >= span.start || units[last.end as usize..span.start as usize].iter().all(|u| *u == u16::from(b'\n'))) =>
            {
                last.end = last.end.max(span.end);
            }
            _ => tidy.push(span),
        }
    }
    tidy.sort_by(|a, b| (a.start, &a.style).cmp(&(b.start, &b.style)));
    tidy
}

// ---- Writing HTML ----

/// Escapes text so that it looks the same, with all its spaces. `starts` and `ends` say whether it does so to a line.
fn escape(out: &mut String, text: &str, starts: bool, ends: bool) {
    let mut before = starts;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&nbsp;&nbsp;&nbsp; "),
            ' ' if before || chars.peek() == Some(&' ') || ends && chars.peek().is_none() => {
                out.push_str("&nbsp;");
                before = false;
                continue;
            }
            '\r' => {}
            c => out.push(c),
        }
        before = c == ' ';
    }
}

/// The lines of a plain text.
fn lines_to_html(text: &str) -> String {
    let mut out = String::new();
    for (i, line) in text.lines().enumerate() {
        if i > 0 {
            out.push_str("<br>\n");
        }
        escape(&mut out, line, true, true);
    }
    out
}

/// One line, which starts at this position of the text.
fn line_to_html(out: &mut String, line: &str, start: u32, spans: &[Span]) {
    let end = start + length(line);
    let mut cuts: Vec<u32> = vec![start, end];
    let mine: Vec<&Span> = spans.iter().filter(|s| s.start < end && s.end > start).collect();
    cuts.extend(mine.iter().flat_map(|s| [s.start, s.end]).filter(|at| (start..end).contains(at)));
    cuts.sort_unstable();
    cuts.dedup();
    let mut rest = line;
    for cut in cuts.windows(2) {
        let mut taken = 0;
        let mut at = cut[0];
        for c in rest.chars() {
            if at >= cut[1] {
                break;
            }
            at += c.len_utf16() as u32;
            taken += c.len_utf8();
        }
        let (part, after) = rest.split_at(taken);
        rest = after;
        let mut styles: Vec<&Style> = mine.iter().filter(|s| s.start <= cut[0] && s.end >= cut[1]).map(|s| &s.style).collect();
        styles.sort();
        let name = |s: &Style| match s {
            Style::Link(_) => "a",
            Style::Bold => "b",
            Style::Italic => "i",
            Style::Underline => "u",
            Style::Strike => "s",
        };
        for style in &styles {
            out.push('<');
            out.push_str(name(style));
            if let Style::Link(to) = style {
                out.push_str(" href=\"");
                escape(out, to, false, false);
                out.push('"');
            }
            out.push('>');
        }
        escape(out, part, cut[0] == start, cut[1] == end);
        for style in styles.iter().rev() {
            out.push_str(&format!("</{}>", name(style)));
        }
    }
}

/// The number that a line of a list begins with, and what it begins with altogether.
fn numbered(line: &str) -> Option<(u32, usize)> {
    let digits = line.bytes().take(4).take_while(u8::is_ascii_digit).count();
    let number = line[..digits].parse().ok()?;
    line[digits..].starts_with(". ").then_some((number, digits + 2))
}

pub(crate) fn to_html(text: &str, spans: &[Span]) -> String {
    let text = text.trim_end();
    let spans = tidy(text, spans);
    let mut out = String::new();
    let mut list: Option<(&str, u32)> = None; // the element, and its last number
    let mut at = 0;
    for line in text.split('\n') {
        let item = match (line.starts_with(BULLET), numbered(line)) {
            (true, _) => Some(("ul", 0, BULLET.len())),
            // Anything can begin with a number. A list counts from one.
            (_, Some((n, skip))) if n == 1 || matches!(list, Some(("ol", last)) if last + 1 == n) => Some(("ol", n, skip)),
            _ => None,
        };
        if let Some((open, _)) = list
            && item.is_none_or(|(kind, n, _)| kind != open || n == 1)
        {
            out.push_str(&format!("</{open}>\n"));
            list = None;
        }
        match item {
            Some((kind, n, skip)) => {
                if list.is_none() {
                    out.push_str(&format!("<{kind}>\n"));
                }
                list = Some((kind, n));
                out.push_str("<li>");
                line_to_html(&mut out, &line[skip..], at + length(&line[..skip]), &spans);
                out.push_str("</li>\n");
            }
            None if line.trim().is_empty() => out.push_str("<div><br></div>\n"),
            None => {
                out.push_str("<div>");
                line_to_html(&mut out, line, at, &spans);
                out.push_str("</div>\n");
            }
        }
        at += length(line) + 1;
    }
    if let Some((open, _)) = list {
        out.push_str(&format!("</{open}>\n"));
    }
    out
}

/// The text for programs that show no HTML: where a link leads stands behind it.
pub(crate) fn to_plain(text: &str, spans: &[Span]) -> String {
    let mut out = String::new();
    let mut at = 0;
    let spans = tidy(text, spans);
    let ends: Vec<(u32, &str)> = spans.iter().filter_map(|s| if let Style::Link(to) = &s.style { Some((s.end, to.as_str())) } else { None }).collect();
    let mut start = 0;
    for c in text.chars().map(Some).chain([None]) {
        for (_, to) in ends.iter().filter(|(end, _)| *end == at) {
            let shown = &out[start..];
            if !shown.ends_with(to) && !to.strip_prefix("mailto:").or(to.split_once("//").map(|(_, rest)| rest)).is_some_and(|short| shown.ends_with(short.trim_end_matches('/'))) {
                out.push_str(&format!(" <{to}>"));
            }
            start = out.len();
        }
        let Some(c) = c else { break };
        out.push(c);
        at += c.len_utf16() as u32;
    }
    out
}

/// A whole message: what was written, then the message it answers or passes on, as [`quote_to_html`] made it.
pub(crate) fn page(own: &str, quote: &str) -> String {
    let between = if quote.is_empty() { "" } else { "<br>\n" };
    format!("<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"></head><body>\n{own}{between}{quote}</body></html>\n")
}

/// The other message below what is written. It has the name that many programs know, to fold it.
pub(crate) fn quote_to_html(intro: &str, text: &str, html: Option<&str>, forwarded: bool) -> String {
    let content = html.map_or_else(|| lines_to_html(text), |html| clean(html, forwarded));
    let intro = if intro.is_empty() { String::new() } else { format!("<div>{}</div>\n", lines_to_html(intro)) };
    if forwarded {
        format!("<div class=\"gmail_quote\">{intro}<br>\n{content}</div>\n")
    } else {
        format!("<div class=\"gmail_quote\">{intro}<blockquote type=\"cite\" style=\"margin:0 0 0 .8ex;border-left:1px solid #ccc;padding-left:1ex\">\n{content}</blockquote></div>\n")
    }
}

// ---- Reading HTML ----

enum Token<'a> {
    Text(&'a str),
    /// The name in lower case, whether it closes, and all that is written in it.
    Tag(String, bool, &'a str),
    /// A comment or a declaration.
    Other,
}

/// Goes through HTML in pieces. The content of scripts and styles is one text.
struct Tokens<'a> {
    rest: &'a str,
    /// Text up to this end tag.
    raw: Option<&'static str>,
}

fn find(text: &str, what: &str) -> Option<usize> {
    text.as_bytes().windows(what.len()).position(|w| w.eq_ignore_ascii_case(what.as_bytes()))
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        let rest = self.rest;
        if rest.is_empty() {
            return None;
        }
        if let Some(until) = self.raw.take() {
            let end = find(rest, until).unwrap_or(rest.len());
            self.rest = &rest[end..];
            return Some(Token::Text(&rest[..end]));
        }
        if let Some(comment) = rest.strip_prefix("<!--") {
            self.rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            return Some(Token::Other);
        }
        let is_tag = |at: usize| rest[at + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || "/!?".contains(c));
        if !rest.starts_with('<') || !is_tag(0) {
            let end = rest.match_indices('<').map(|(at, _)| at).find(|at| *at > 0 && is_tag(*at)).unwrap_or(rest.len());
            self.rest = &rest[end..];
            return Some(Token::Text(&rest[..end]));
        }
        // A `>` in quotes does not end it.
        let (mut quote, mut end) = (None, None);
        for (at, b) in rest.bytes().enumerate().skip(1) {
            match (quote, b) {
                (Some(q), b) if q == b => quote = None,
                (None, b'"' | b'\'') if rest.as_bytes()[at - 1] == b'=' => quote = Some(b),
                (None, b'>') => {
                    end = Some(at);
                    break;
                }
                _ => {}
            }
        }
        // One that never ends. The quotes may be to blame.
        let Some(end) = end.or_else(|| rest.find('>')) else {
            self.rest = "";
            return None;
        };
        self.rest = &rest[end + 1..];
        let tag = &rest[1..end];
        if tag.starts_with(['!', '?']) {
            return Some(Token::Other);
        }
        let (closes, tag) = tag.strip_prefix('/').map_or((false, tag), |tag| (true, tag));
        let end = tag.find(|c: char| c.is_ascii_whitespace() || c == '/').unwrap_or(tag.len());
        let name = tag[..end].to_ascii_lowercase();
        if !closes {
            self.raw = match name.as_str() {
                "script" => Some("</script"),
                "style" => Some("</style"),
                "title" => Some("</title"),
                _ => None,
            };
        }
        Some(Token::Tag(name, closes, &tag[end..]))
    }
}

fn tokens(html: &str) -> Tokens<'_> {
    Tokens { rest: html, raw: None }
}

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let (c, length) = entity(rest).unwrap_or((c, c.len_utf8()));
        out.push(c);
        rest = &rest[length..];
    }
    out
}

/// The attributes of a tag, with names in lower case.
fn attributes(tag: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut rest = tag;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        let end = rest.find(|c: char| c.is_ascii_whitespace() || c == '=' || c == '/').unwrap_or(rest.len());
        if rest.is_empty() {
            return found;
        }
        let name = rest[..end].to_ascii_lowercase();
        rest = rest[end..].trim_start();
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            (value, rest) = match after.chars().next() {
                Some(q @ ('"' | '\'')) => after[1..].split_once(q).unwrap_or((&after[1..], "")),
                _ => after.split_at(after.find(|c: char| c.is_ascii_whitespace()).unwrap_or(after.len())),
            };
        } else if end == 0 {
            return found; // nothing that makes sense
        }
        found.push((name, unescape(value)));
    }
}

#[derive(Default)]
struct Reader {
    out: String,
    /// The length of `out`.
    at: u32,
    spans: Vec<Span>,
    /// What is open, with the styles it brought and where they began.
    open: Vec<(String, Vec<(Style, u32)>)>,
    /// How many quotes are open.
    quotes: usize,
    /// The open lists, with the next number of those that count.
    lists: Vec<Option<u32>>,
    /// Stands in front of the next text.
    marker: String,
    /// The line has text on it.
    begun: bool,
    /// The last character is a space that the end of the line swallows.
    soft: bool,
    /// An empty line has to come before the next text.
    gap: bool,
    lossy: bool,
    quoted: bool,
    /// Open elements that keep their spaces and lines.
    exact: Vec<usize>,
}

impl Reader {
    fn push(&mut self, text: &str) {
        self.out.push_str(text);
        self.at += length(text);
    }

    /// Begins a line, if it has not begun.
    fn begin(&mut self) {
        if self.begun {
            return;
        }
        let before = self.at;
        if std::mem::take(&mut self.gap) && !self.out.is_empty() && !self.out.ends_with("\n\n") {
            self.push("\n");
        }
        let start = "> ".repeat(self.quotes) + &std::mem::take(&mut self.marker);
        self.push(&start);
        self.begun = true;
        // What was opened just before begins with the text.
        let now = self.at;
        self.open.iter_mut().flat_map(|(_, styles)| styles).filter(|(_, at)| *at >= before).for_each(|(_, at)| *at = now);
    }

    fn end_line(&mut self) {
        if std::mem::take(&mut self.soft) {
            self.out.pop();
            self.at -= 1;
            let at = self.at;
            self.spans.iter_mut().for_each(|s| s.end = s.end.min(at));
        }
        self.push("\n");
        self.begun = false;
    }

    /// What comes next stands on a line of its own.
    fn block(&mut self) {
        if self.begun {
            self.end_line();
        }
    }

    fn line_break(&mut self) {
        if !self.begun && (self.quotes > 0 || self.gap || !self.marker.is_empty()) {
            self.begin();
        }
        self.end_line();
    }

    fn text(&mut self, text: &str) {
        let mut rest = text;
        while let Some(c) = rest.chars().next() {
            if c.is_ascii_whitespace() {
                rest = &rest[1..];
                if !self.exact.is_empty() {
                    match c {
                        '\n' => self.line_break(),
                        '\r' => {}
                        _ => {
                            self.begin();
                            self.push(" ");
                        }
                    }
                    continue;
                }
                if self.begun && !self.soft {
                    self.push(" ");
                    self.soft = true;
                }
                continue;
            }
            let (c, length) = entity(rest).unwrap_or((c, c.len_utf8()));
            rest = &rest[length..];
            self.begin();
            let c = if c == '\u{a0}' { ' ' } else { c };
            self.push(c.encode_utf8(&mut [0; 4]));
            self.soft = false;
        }
    }

    fn close(&mut self, name: &str) {
        let Some(at) = self.open.iter().rposition(|(n, _)| n == name) else { return };
        while self.open.len() > at {
            self.exact.pop_if(|n| *n == self.open.len());
            let (name, styles) = self.open.pop().expect("there is one");
            let end = self.at;
            self.spans.extend(styles.into_iter().filter(|(_, start)| *start < end).map(|(style, start)| Span { start, end, style }));
            match name.as_str() {
                "blockquote" => {
                    self.block();
                    self.quotes -= 1;
                }
                "ul" | "ol" => {
                    self.block();
                    self.lists.pop();
                    self.marker.clear();
                }
                "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "table" => {
                    self.block();
                    self.gap = true;
                }
                "div" | "li" | "tr" | "pre" | "center" | "section" | "article" => self.block(),
                "td" | "th" => self.text(" "),
                _ => {}
            }
        }
    }

    fn tag(&mut self, name: String, attributes: &[(String, String)]) {
        let value = |name: &str| attributes.iter().find(|(n, _)| n == name).map(|(_, value)| value.as_str());
        let mut styles = Vec::new();
        let mut exact = name == "pre";
        match name.as_str() {
            "br" => return self.line_break(),
            "html" | "head" | "body" | "meta" | "title" | "span" | "tbody" => {}
            "p" | "div" => {
                self.close("p");
                self.block();
                self.gap |= name == "p";
            }
            "b" | "strong" => styles.push(Style::Bold),
            "i" | "em" => styles.push(Style::Italic),
            "u" | "ins" => styles.push(Style::Underline),
            "s" | "strike" | "del" => styles.push(Style::Strike),
            "a" => {
                self.close("a");
                let to = value("href").unwrap_or_default().trim();
                if is_safe(to) {
                    styles.push(Style::Link(to.into()));
                }
            }
            "ul" | "ol" => {
                self.close("p");
                self.block();
                self.lossy |= !self.lists.is_empty();
                let first = value("start").and_then(|n| n.parse().ok()).unwrap_or(1);
                self.lossy |= first != 1;
                self.lists.push((name == "ol").then_some(first));
            }
            "li" => {
                if self.open.iter().rposition(|(n, _)| n == "li") > self.open.iter().rposition(|(n, _)| n == "ul" || n == "ol") {
                    self.close("li");
                }
                self.block();
                let depth = self.lists.len().saturating_sub(1);
                let marker = match self.lists.last_mut() {
                    Some(Some(n)) => {
                        *n = n.saturating_add(1);
                        format!("{}. ", *n - 1)
                    }
                    _ => BULLET.into(),
                };
                self.marker = "  ".repeat(depth) + &marker;
            }
            "blockquote" => {
                self.close("p");
                self.block();
                self.quotes += 1;
                self.quoted = true;
                self.open.push((name, Vec::new()));
                return; // its line at the side is no loss
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.close("p");
                self.block();
                self.gap = true;
                self.lossy = true;
                styles.push(Style::Bold);
            }
            "img" => {
                self.lossy = true;
                let alt = value("alt").unwrap_or_default().to_string();
                return self.text(&alt);
            }
            "hr" | "tr" | "table" | "pre" | "center" | "section" | "article" => {
                self.block();
                self.lossy = true;
            }
            _ => self.lossy = true,
        }
        for (name, value) in value("style").unwrap_or_default().split(';').filter_map(|s| s.split_once(':')) {
            let value = value.trim().to_ascii_lowercase();
            match name.trim().to_ascii_lowercase().as_str() {
                "font-weight" => {
                    styles.retain(|s| *s != Style::Bold);
                    if value.starts_with("bold") || value.parse().is_ok_and(|n: u32| n >= 600) {
                        styles.push(Style::Bold);
                    }
                }
                "font-style" if value == "italic" => styles.push(Style::Italic),
                "text-decoration" | "text-decoration-line" => {
                    if value.contains("underline") {
                        styles.push(Style::Underline);
                    }
                    if value.contains("line-through") {
                        styles.push(Style::Strike);
                    }
                }
                "white-space" if value.starts_with("pre") || value == "break-spaces" => exact = true,
                "direction" => {}
                other if other.starts_with("margin") || other.starts_with("padding") => {}
                _ => self.lossy = true,
            }
        }
        self.lossy |= ["bgcolor", "color", "face", "size", "background", "align"].iter().any(|name| value(name).is_some());
        if !matches!(name.as_str(), "meta" | "hr" | "link" | "base" | "input" | "col" | "wbr" | "area") && self.open.len() < 500 {
            let at = self.at;
            self.open.push((name, styles.into_iter().map(|s| (s, at)).collect()));
            if exact {
                self.exact.push(self.open.len());
            }
        }
    }
}

/// Whether HTML says more than its plain text does.
pub(crate) fn has_layout(html: &str) -> bool {
    let (rich, lossy) = read(html);
    lossy || !rich.spans.is_empty()
}

/// Reads HTML as text with simple formatting. Quotes get `> ` in front of their lines, as in plain mail.
pub(crate) fn from_html(html: &str) -> Rich {
    read(html).0
}

/// Also returns whether something was left out, in quotes or outside of them.
fn read(html: &str) -> (Rich, bool) {
    let mut reader = Reader::default();
    let mut hidden = false;
    for token in tokens(html) {
        match token {
            Token::Text(text) if hidden => reader.lossy |= !text.trim().is_empty(),
            Token::Text(text) => reader.text(text),
            Token::Tag(name, closes, _) if matches!(name.as_str(), "style" | "script") => hidden = !closes,
            Token::Tag(name, closes, _) if name == "title" => hidden = !closes,
            Token::Tag(name, true, _) => reader.close(&name),
            Token::Tag(name, false, rest) => reader.tag(name, &attributes(rest)),
            Token::Other => {}
        }
    }
    while let Some((name, _)) = reader.open.last() {
        let name = name.clone();
        reader.close(&name);
    }
    let text = reader.out.trim_end().to_string();
    let spans = tidy(&text, &reader.spans);
    (Rich { text, spans, complete: !reader.lossy && !reader.quoted }, reader.lossy)
}

impl Rich {
    /// Without empty lines at the start.
    pub(crate) fn trimmed(mut self) -> Rich {
        let text = self.text.trim_start_matches('\n');
        let gone = (self.text.len() - text.len()) as u32;
        self.text = text.to_string();
        for span in &mut self.spans {
            span.start = span.start.saturating_sub(gone);
            span.end = span.end.saturating_sub(gone);
        }
        self
    }
}

/// HTML of another message as a part of a page. What belongs to a page of its own is left out, and so is what no mail
/// needs. Its `styles` could change how the text above looks, so only a message that is passed on keeps them.
/// Pictures inside of the message are not sent along, so their names stand in for them.
pub(crate) fn clean(html: &str, styles: bool) -> String {
    let mut out = String::new();
    let (mut keep, mut has_body) = (true, false);
    for token in tokens(html) {
        match token {
            Token::Text(text) => if keep { out.push_str(text) },
            Token::Other => {}
            Token::Tag(name, closes, rest) => match name.as_str() {
                "script" | "title" => keep = closes,
                "style" if !styles => keep = closes,
                "html" | "head" | "meta" | "link" | "base" | "iframe" | "object" | "embed" | "form" => {}
                // It can have the background of everything.
                "body" if closes && !has_body => {}
                "body" => {
                    has_body = !closes;
                    out.push_str(if closes { "</div" } else { "<div" });
                    out.push_str(rest);
                    out.push('>');
                }
                "img" if attributes(rest).iter().any(|(n, v)| n == "src" && v.trim().get(..4).is_some_and(|s| s.eq_ignore_ascii_case("cid:"))) => {
                    let alt = attributes(rest).into_iter().find(|(n, _)| n == "alt").map(|(_, alt)| alt).unwrap_or_default();
                    escape(&mut out, &alt, false, false);
                }
                _ => {
                    out.push_str(if closes { "</" } else { "<" });
                    out.push_str(&name);
                    out.push_str(rest);
                    out.push('>');
                }
            },
        }
    }
    out
}

/// Takes the message that is being answered or passed on off the end of a draft: what was written, and that message.
/// None if there is no such message, or if there is more text below it.
pub(crate) fn split_quote(html: &str) -> Option<(&str, &str)> {
    let position = |rest: &str| html.len() - rest.len();
    let mut all = tokens(html);
    let (mut start, mut inside, mut depth) = (None, String::new(), 0);
    loop {
        let before = position(all.rest);
        let Some(token) = all.next() else { break };
        match token {
            Token::Text(text) if start.is_some() && depth == 0 && !unescape(text).trim().is_empty() => return None,
            Token::Tag(name, closes, rest) if depth > 0 => {
                if name == inside {
                    depth = if closes { depth - 1 } else { depth + 1 };
                }
                let _ = rest;
            }
            Token::Tag(name, false, rest) => {
                let is = |attribute: &str, what: &str| attributes(rest).iter().any(|(n, v)| n == attribute && v.contains(what));
                let is_quote = is("class", "gmail_quote") || is("class", "moz-cite-prefix") || name == "blockquote" && is("type", "cite");
                if is_quote {
                    start.get_or_insert(before);
                    (inside, depth) = (name, 1);
                } else if start.is_some() && name == "img" {
                    return None;
                }
            }
            _ => {}
        }
    }
    start.map(|at| html.split_at(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(start: u32, end: u32, style: Style) -> Span {
        Span { start, end, style }
    }

    fn body(html: &str) -> Rich {
        from_html(&page(html, ""))
    }

    #[test]
    fn writes_and_reads_the_same() {
        let link = Style::Link("https://example.org/?a=1&b=\"2\"".into());
        let text = "\n\nHallo 😀 Nora,\n  zwei  Leerzeichen <b>&amp;\n\n• eins\n• zwei\n1. a\n2. b\n1. neu\n2026. kein Punkt\n-- \nJörg";
        let at = |what: &str| length(&text[..text.find(what).unwrap()]);
        let spans = vec![
            span(at("Hallo"), at(" Nora"), Style::Bold),
            span(at("😀"), at("Nora"), Style::Italic),
            span(at("eins"), at("zwei\n1") + 4, Style::Underline),
            span(at("a\n2"), at("a\n2") + 1, link.clone()),
            span(at("Jörg"), at("Jörg") + 4, Style::Strike),
        ];
        let html = to_html(text, &spans);
        let read = body(&html);
        assert_eq!(read.text, text, "{html}");
        // In a list, the points do not have the style.
        let mut expected = spans.clone();
        expected[2] = span(at("eins"), at("eins") + 4, Style::Underline);
        expected.insert(3, span(at("zwei\n1"), at("zwei\n1") + 4, Style::Underline));
        assert_eq!(read.spans, expected, "{html}");
        assert!(read.complete);
        assert_eq!(to_html(&read.text, &read.spans), html);
        assert!(html.contains("<b>Hallo </b><b><i>😀</i></b><i> </i>Nora") && html.matches("<ol>").count() == 2, "{html}");
        assert!(html.contains("&nbsp; zwei&nbsp; Leerzeichen &lt;b&gt;&amp;amp;"), "{html}");
    }

    #[test]
    fn plain_text_says_where_links_lead() {
        let link = |start, end, to: &str| span(start, end, Style::Link(to.into()));
        let spans = [link(4, 8, "https://x.example/a"), link(9, 18, "https://x.example/"), link(19, 26, "mailto:a@b.org"), span(0, 3, Style::Bold)];
        assert_eq!(to_plain("See this x.example a@b.org", &spans), "See this <https://x.example/a> x.example a@b.org");
    }

    #[test]
    fn knows_what_needs_its_layout() {
        for plain in ["<div>Hi<br></div>", "Hi<blockquote class=\"gmail_quote\" style=\"border-left:1px solid\"><div>a</div></blockquote>"] {
            assert!(!has_layout(plain));
        }
        for more in ["<b>x</b>", "<table><tr><td>x", "<blockquote><font color=red>x</font></blockquote>"] {
            assert!(has_layout(more));
        }
    }

    #[test]
    fn does_not_trust_ranges_or_links() {
        let spans = [span(3, 99, Style::Bold), span(9, 12, Style::Bold), span(2, 1, Style::Bold), span(0, 2, Style::Link("javascript:x".into()))];
        assert_eq!(to_html("abcd", &spans), "<div>abc<b>d</b></div>\n");
        // In the middle of a character.
        assert!(to_html("😀b", &[span(1, 2, Style::Bold)]).contains('😀'));
        assert_eq!(body("<a href='javascript:alert(1)'>x</a>").spans, []);
        assert_eq!(tidy("ab\ncd", &[span(0, 2, Style::Bold), span(3, 5, Style::Bold), span(1, 4, Style::Bold)]), [span(0, 5, Style::Bold)]);
    }

    #[test]
    fn reads_what_other_programs_write() {
        let gmail = body("<div dir=\"ltr\">Hi <b>you</b><div><br></div><div>See <a href=\"https://x.example/a\">this</a></div><ul><li>one</li><li>two<br></li></ul></div>");
        assert_eq!(gmail.text, "Hi you\n\nSee this\n• one\n• two");
        assert_eq!(gmail.spans, [span(3, 6, Style::Bold), span(12, 16, Style::Link("https://x.example/a".into()))]);
        assert!(gmail.complete);
        let thunderbird = body("<p>Hello <i>you</i>,</p>\n<p>next<br>\n</p>\n<pre class=\"moz-signature\">-- </pre>");
        assert_eq!((thunderbird.text.as_str(), thunderbird.complete), ("Hello you,\n\nnext\n\n--", false));
        assert_eq!(body("<p style=\"margin:0;font-weight:700\">a <span style='text-decoration: underline'>b</span></p>").spans, [span(0, 3, Style::Bold), span(2, 3, Style::Underline)]);
        assert_eq!(body("<b style=\"font-weight:normal\">a</b>").spans, []);
        for more in ["<span style='color:red'>x</span>", "<table><tr><td>x</td></tr></table>", "<h1>x</h1>", "<font size=3>x</font>", "<img src=a alt=x>", "<style>a{}</style>x", "<ul><li>x<ul><li>y</li></ul></li></ul>"] {
            let read = body(more);
            assert!(!read.complete && read.text.contains('x'), "{more} {read:?}");
        }
        assert_eq!(body("a<blockquote>b<br><br>c<blockquote>d</blockquote></blockquote>e").text, "a\n> b\n> \n> c\n> > d\ne");
        assert_eq!(body("<div><br></div><div><b>x</b></div>").trimmed(), Rich { text: "x".into(), spans: vec![span(0, 1, Style::Bold)], complete: true });
        for odd in ["<", "<a", "a < b", "<b", "</b></b>", "<a href=\"x>y", "<li>x", "<!-- x", "<b/>x", "<=>", "< b>", "<style>", "<p><p><li></ul>"] {
            from_html(odd); // must not fail
        }
        assert_eq!(body("<div style='white-space: pre-wrap'>a  b\nc</div> <div>d\n e</div>").text, "a  b\nc\nd e");
        assert_eq!(body("a < b &lt; c").text, "a < b < c");
        assert_eq!(body("<a title=\"x > y\" href=\"https://x.example\">z</a>").text, "z");
    }

    #[test]
    fn keeps_the_layout_of_other_messages() {
        let html = "<!DOCTYPE html><html><head><title>T</title><style>p{color:red}</style></head><body bgcolor=\"#eee\"><script>evil()</script><!--[if mso]>x<![endif]-->\
                    <table><tr><td>Hi<img src=\"cid:1@x\" alt=\"Lo<go\"><img src='https://x.example/a.png'></td></tr></table></body></html>";
        let quote = quote_to_html("From: Nora\nTo: Bob <bob@example.org>", "", Some(html), true);
        assert!(quote.contains("From: Nora<br>\nTo: Bob &lt;bob@example.org&gt;"));
        assert!(quote.contains("<style>p{color:red}</style><div bgcolor=\"#eee\"><table><tr><td>HiLo&lt;go<img src='https://x.example/a.png'></td></tr></table></div>"), "{quote}");
        assert!(!["evil", "title", "mso", "cid:"].iter().any(|bad| quote.contains(bad)), "{quote}");
        let reply = quote_to_html("Nora wrote:", "", Some(html), false);
        assert!(!reply.contains("color:red") && reply.contains("<blockquote"));
        assert!(quote_to_html("Nora wrote:", "a\n  <b>", None, false).contains("a<br>\n&nbsp; &lt;b&gt;"));

        // Read back, both stay apart.
        for quote in [quote, reply] {
            let whole = page(&to_html("Hello\n", &[]), &quote);
            let (own, there) = split_quote(&whole).unwrap();
            assert_eq!((from_html(own).text.as_str(), from_html(own).complete), ("Hello", true));
            assert_eq!(clean(there, true).trim(), quote.trim());
        }
        let thunderbird = "<p>Yes</p><div class=\"moz-cite-prefix\">On Monday:<br></div><blockquote type=\"cite\" cite=\"mid:1\"><p>Hi</p></blockquote>";
        assert_eq!(split_quote(thunderbird).map(|(own, _)| own), Some("<p>Yes</p>"));
        assert_eq!(split_quote(&format!("{thunderbird}<p>below</p>")), None);
        assert_eq!(split_quote("<p>Yes</p>"), None);
    }
}
