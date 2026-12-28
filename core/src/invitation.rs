//! Invitations to events, which come as a calendar file in a mail (iCalendar, RFC 5545), and the answers to them
//! (iTIP, RFC 5546), which go back the same way.

use crate::text::Address;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp, Zoned};
use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Yes,
    Maybe,
    No,
}

impl Answer {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Answer::Yes => "ACCEPTED",
            Answer::Maybe => "TENTATIVE",
            Answer::No => "DECLINED",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        [Answer::Yes, Answer::Maybe, Answer::No].into_iter().find(|a| text.eq_ignore_ascii_case(a.as_str()))
    }
}

/// What the message is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// Asks whether the user comes.
    Request,
    /// Tells of an event without asking, such as a booking.
    Notice,
    Cancelled,
    /// Somebody answers. The answer is the one of the only person in it.
    Answer,
    /// Somebody would like another time.
    Counter,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Person {
    pub address: Address,
    pub answer: Option<Answer>,
}

/// An event as a mail tells of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub purpose: Purpose,
    pub uid: String,
    /// Which one of a series this is about. Empty for all of it.
    pub occurrence: String,
    /// Grows with every change that matters.
    pub sequence: i64,
    pub title: String,
    pub place: String,
    pub notes: String,
    /// In milliseconds since 1970. For whole days, the first moment in UTC.
    pub start: i64,
    /// The moment after its end.
    pub end: i64,
    pub all_day: bool,
    /// How it repeats, as calendars write it, such as `FREQ=WEEKLY`. Empty if it does not.
    pub rule: String,
    pub organizer: Option<Address>,
    pub people: Vec<Person>,
}

/// A line, such as `DTSTART;TZID=Europe/Berlin:20260105T100000`.
struct Line<'a> {
    whole: &'a str,
    name: String,
    parameters: Vec<(String, &'a str)>,
    value: &'a str,
}

impl<'a> Line<'a> {
    fn parse(whole: &'a str) -> Option<Self> {
        let (mut quoted, mut cuts, mut colon) = (false, Vec::new(), None);
        for (at, b) in whole.bytes().enumerate() {
            match b {
                b'"' => quoted = !quoted,
                b';' if !quoted => cuts.push(at),
                b':' if !quoted => {
                    colon = Some(at);
                    break;
                }
                _ => {}
            }
        }
        let colon = colon?;
        cuts.push(colon);
        let parameters = cuts.windows(2).filter_map(|c| {
            let (name, value) = whole[c[0] + 1..c[1]].split_once('=')?;
            Some((name.trim().to_ascii_uppercase(), value.trim().trim_matches('"')))
        });
        Some(Line { whole, name: whole[..cuts[0]].trim().to_ascii_uppercase(), parameters: parameters.collect(), value: whole[colon + 1..].trim() })
    }

    fn parameter(&self, name: &str) -> &'a str {
        self.parameters.iter().find(|(n, _)| n == name).map_or("", |(_, value)| value)
    }

    fn address(&self) -> Option<Address> {
        // Some put the address elsewhere, when the value is a name in their directory.
        let mail = |text: &'a str| text.get(..7).filter(|s| s.eq_ignore_ascii_case("mailto:")).map(|_| text[7..].trim());
        let email = mail(self.value).or_else(|| Some(self.parameter("EMAIL"))).filter(|e| e.contains('@') && !e.contains([' ', '<', '>', ',']))?;
        let name = self.parameter("CN");
        Some(Address { name: if name.eq_ignore_ascii_case(email) { String::new() } else { name.into() }, email: email.into() })
    }
}

/// Long lines go on in the next one, after a space.
fn unfold(ics: &str) -> String {
    ics.replace("\r\n", "\n").replace('\r', "\n").replace("\n ", "").replace("\n\t", "")
}

fn text(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(c) => out.push(c),
                None => {}
            },
            c => out.push(c),
        }
    }
    out.trim().to_string()
}

struct Calendar<'a> {
    method: String,
    /// The lines of the event, without what is nested in it, such as reminders.
    event: Vec<Line<'a>>,
    /// The time zones, each with its first and its last line.
    zones: Vec<Vec<Line<'a>>>,
}

impl<'a> Calendar<'a> {
    /// `ics` has no folded lines.
    fn parse(ics: &'a str) -> Option<Self> {
        let (mut method, mut events, mut zones) = (String::new(), Vec::<Vec<Line>>::new(), Vec::<Vec<Line>>::new());
        let mut open: Vec<String> = Vec::new();
        for line in ics.lines().filter_map(Line::parse) {
            let kind = line.value.to_ascii_uppercase();
            if line.name == "BEGIN" {
                match kind.as_str() {
                    "VEVENT" => events.push(Vec::new()),
                    "VTIMEZONE" => zones.push(Vec::new()),
                    _ => {}
                }
                open.push(kind);
                if open.iter().any(|o| o == "VTIMEZONE") {
                    zones.last_mut()?.push(line);
                }
                continue;
            }
            if open.iter().any(|o| o == "VTIMEZONE") {
                let ends = line.name == "END";
                zones.last_mut()?.push(line);
                if ends {
                    open.pop();
                }
                continue;
            }
            match open.last().map(String::as_str) {
                _ if line.name == "END" => _ = open.pop(),
                Some("VCALENDAR") if line.name == "METHOD" => method = kind,
                Some("VEVENT") => events.last_mut()?.push(line),
                _ => {}
            }
        }
        // The series itself says more than what differs on one day.
        let whole = events.iter().position(|e| e.iter().all(|l| l.name != "RECURRENCE-ID")).unwrap_or(0);
        (whole < events.len()).then(|| Calendar { method, event: events.swap_remove(whole), zones })
    }

    fn line(&self, name: &str) -> Option<&Line<'a>> {
        self.event.iter().find(|l| l.name == name)
    }

    fn text(&self, name: &str) -> String {
        self.line(name).map(|l| text(l.value)).unwrap_or_default()
    }

    /// When a line says, and whether that is a day.
    fn time(&self, line: &Line) -> Option<(Zoned, bool)> {
        let value = line.value;
        if value.len() == 8 {
            return Some((Date::strptime("%Y%m%d", value).ok()?.to_zoned(TimeZone::UTC).ok()?, true));
        }
        let local = DateTime::strptime("%Y%m%dT%H%M%S", value.trim_end_matches(['Z', 'z'])).ok()?;
        let zone = if value.ends_with(['Z', 'z']) { TimeZone::UTC } else { self.zone(line.parameter("TZID")) };
        Some((local.to_zoned(zone).ok()?, false))
    }

    fn zone(&self, name: &str) -> TimeZone {
        // Some write more in front, such as `/freeassociation.sourceforge.net/Europe/Berlin`.
        let parts: Vec<&str> = name.split('/').collect();
        let short = parts[parts.len().saturating_sub(2)..].join("/");
        let known = [name, &short].into_iter().filter(|n| !n.is_empty()).find_map(|n| TimeZone::get(n).ok());
        let described = || {
            let is_it = |z: &&Vec<Line>| z.iter().any(|l| l.name == "TZID" && l.value.trim_matches('"') == name);
            described_zone(self.zones.iter().find(is_it)?)
        };
        // Without a zone, it is the time wherever one is.
        known.or_else(described).unwrap_or_else(TimeZone::system)
    }
}

/// The rules of a zone that has a name only its author knows, as Outlook writes them.
fn described_zone(lines: &[Line]) -> Option<TimeZone> {
    struct Half { since: DateTime, offset: String, rule: Option<String> }
    let mut halves: [Option<Half>; 2] = [None, None];
    let mut begun: Option<usize> = None;
    for (i, line) in lines.iter().enumerate() {
        let which = ["STANDARD", "DAYLIGHT"].iter().position(|k| line.value.eq_ignore_ascii_case(k));
        match (line.name.as_str(), which, begun) {
            ("BEGIN", Some(_), _) => begun = Some(i),
            ("END", Some(which), Some(from)) => {
                let value = |name: &str| lines[from..i].iter().find(|l| l.name == name).map(|l| l.value);
                let since = DateTime::strptime("%Y%m%dT%H%M%S", value("DTSTART")?).ok()?;
                let offset = value("TZOFFSETTO")?;
                // Counted the other way around there.
                let sign = if offset.starts_with('-') { "" } else { "-" };
                let digits = offset.trim_start_matches(['+', '-']);
                let offset = format!("{sign}{}:{}", digits.get(..2)?, digits.get(2..4)?);
                let rule = value("RRULE").and_then(|rule| {
                    let part = |name: &str| rule.split(';').filter_map(|p| p.split_once('=')).find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v);
                    let month: u8 = part("BYMONTH")?.parse().ok()?;
                    let day = part("BYDAY")?;
                    let (week, day) = day.split_at_checked(day.len().checked_sub(2)?)?;
                    let day = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"].iter().position(|d| d.eq_ignore_ascii_case(day))?;
                    let week = match week.trim_start_matches('+').parse().ok()? {
                        -1 => 5,
                        n @ 1..=4 => n,
                        _ => return None,
                    };
                    Some(format!("M{month}.{week}.{day}/{}:{:02}", since.hour(), since.minute()))
                });
                if halves[which].as_ref().is_none_or(|h| h.since < since) {
                    halves[which] = Some(Half { since, offset, rule });
                }
                begun = None;
            }
            _ => {}
        }
    }
    let [standard, daylight] = halves;
    let standard = standard?;
    let rules = match daylight.map(|d| (d.offset, d.rule, standard.rule)) {
        Some((offset, Some(starts), Some(ends))) => format!("<S>{}<D>{offset},{starts},{ends}", standard.offset),
        _ => format!("<S>{}", standard.offset),
    };
    TimeZone::posix(&rules.replace("<S>", "<STD>").replace("<D>", "<DST>")).ok()
}

/// Reads what a calendar file in a mail says. None if there is no event in it.
pub(crate) fn read(ics: &str) -> Option<Event> {
    let ics = unfold(ics);
    let calendar = Calendar::parse(&ics)?;
    let (start, all_day) = calendar.time(calendar.line("DTSTART")?)?;
    let end = match (calendar.line("DTEND"), calendar.line("DURATION")) {
        (Some(end), _) => calendar.time(end).map(|(end, _)| end),
        (_, Some(length)) => length.value.parse::<Span>().ok().and_then(|length| start.checked_add(length).ok()),
        _ if all_day => start.tomorrow().ok(),
        _ => None,
    };
    let (start, end) = (start.timestamp().as_millisecond(), end.map(|e| e.timestamp().as_millisecond()));
    let person = |line: &Line| Some(Person { address: line.address()?, answer: Answer::parse(line.parameter("PARTSTAT")) });
    let cancelled = calendar.line("STATUS").is_some_and(|l| l.value.eq_ignore_ascii_case("CANCELLED"));
    Some(Event {
        purpose: match calendar.method.as_str() {
            "CANCEL" => Purpose::Cancelled,
            _ if cancelled => Purpose::Cancelled,
            "REQUEST" => Purpose::Request,
            "REPLY" => Purpose::Answer,
            "COUNTER" => Purpose::Counter,
            _ => Purpose::Notice,
        },
        uid: calendar.line("UID").map(|l| l.value.to_string()).unwrap_or_default(),
        occurrence: calendar.line("RECURRENCE-ID").map(|l| calendar.time(l).map_or(l.value.to_string(), |(t, _)| t.timestamp().to_string())).unwrap_or_default(),
        sequence: calendar.line("SEQUENCE").and_then(|l| l.value.parse().ok()).unwrap_or(0),
        title: calendar.text("SUMMARY"),
        place: calendar.text("LOCATION"),
        notes: calendar.text("DESCRIPTION"),
        start,
        end: end.filter(|end| *end > start).unwrap_or(start),
        all_day,
        rule: calendar.line("RRULE").map(|l| l.value.to_string()).unwrap_or_default(),
        organizer: calendar.line("ORGANIZER").and_then(Line::address),
        people: calendar.event.iter().filter(|l| l.name == "ATTENDEE").filter_map(person).collect(),
    })
}

/// The answer to an invitation, for the calendar of the one who sent it.
pub(crate) fn answer(ics: &str, me: &Address, answer: Answer) -> Option<String> {
    let ics = unfold(ics);
    let calendar = Calendar::parse(&ics)?;
    let mut out = String::new();
    let mut add = |line: &str| {
        // At most 75 bytes, and the space counts.
        let (mut width, mut most) = (0, 75);
        for c in line.chars().filter(|c| !c.is_control() || *c == '\t') {
            if width + c.len_utf8() > most {
                out.push_str("\r\n ");
                (width, most) = (0, 74);
            }
            out.push(c);
            width += c.len_utf8();
        }
        out.push_str("\r\n");
    };
    ["BEGIN:VCALENDAR", "PRODID:-//Hauspost//EN", "VERSION:2.0", "METHOD:REPLY"].into_iter().for_each(&mut add);
    calendar.zones.iter().flatten().for_each(|l| add(l.whole));
    add("BEGIN:VEVENT");
    // As they came, so that it is recognized.
    let same = ["UID", "RECURRENCE-ID", "SEQUENCE", "DTSTART", "DTEND", "DURATION", "SUMMARY", "ORGANIZER"];
    same.iter().filter_map(|name| calendar.line(name)).for_each(|l| add(l.whole));
    let mut stamp = String::new();
    let _ = write!(stamp, "DTSTAMP:{}", Timestamp::now().strftime("%Y%m%dT%H%M%SZ"));
    add(&stamp);
    let there = calendar.event.iter().find(|l| l.name == "ATTENDEE" && l.address().is_some_and(|a| a.email.eq_ignore_ascii_case(&me.email)));
    let name = Some(me.name.as_str()).filter(|n| !n.is_empty()).or(there.map(|l| l.parameter("CN"))).unwrap_or_default().replace('"', "'");
    let name = if name.is_empty() { name } else { format!(";CN=\"{name}\"") };
    let to = there.map_or_else(|| format!("mailto:{}", me.email), |l| l.value.to_string());
    add(&format!("ATTENDEE;PARTSTAT={}{name}:{to}", answer.as_str()));
    ["END:VEVENT", "END:VCALENDAR"].into_iter().for_each(&mut add);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(time: &str) -> i64 {
        time.parse::<Timestamp>().unwrap().as_millisecond()
    }

    fn calendar(event: &str) -> String {
        format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\n{event}\r\nBEGIN:VALARM\r\nDESCRIPTION:no\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n")
    }

    const OUTLOOK: &str = "BEGIN:VCALENDAR\nMETHOD:REQUEST\nBEGIN:VTIMEZONE\nTZID:Mitteleuropa (eigene)\nBEGIN:STANDARD\nDTSTART:16010101T030000\nTZOFFSETFROM:+0200\n\
TZOFFSETTO:+0100\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10\nEND:STANDARD\nBEGIN:DAYLIGHT\nDTSTART:16010101T020000\nTZOFFSETFROM:+0100\nTZOFFSETTO:+0200\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3\nEND:DAYLIGHT\nEND:VTIMEZONE\nBEGIN:VEVENT\n\
ORGANIZER;CN=\"Lindqvist; Nora: X\":MAILTO:nora@example.net\nATTENDEE;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE;CN=Bob:mailto:Bob@example.org\n\
ATTENDEE;PARTSTAT=ACCEPTED;CN=per@example.net:mailto:per@example.net\nUID:040000\nSUMMARY;LANGUAGE=de:Größe\\, Farbe\\; und\\nmehr und noch viel mehr Text\\, der nich\n t in eine Zeile passt\n\
DTSTART;TZID=\"Mitteleuropa (eigene)\":20260701T100000\nDTEND;TZID=\"Mitteleuropa (eigene)\":20260701T113000\nSEQUENCE:2\nLOCATION:\nRRULE:FREQ=WEEKLY;COUNT=3\nEND:VEVENT\nEND:VCALENDAR\n";

    #[test]
    fn reads_an_invitation() {
        let e = read(OUTLOOK).unwrap();
        assert_eq!((e.start, e.end, e.all_day), (at("2026-07-01T08:00:00Z"), at("2026-07-01T09:30:00Z"), false));
        assert_eq!(read(&OUTLOOK.replace("20260701", "20261201")).unwrap().start, at("2026-12-01T09:00:00Z"));
        assert_eq!((e.purpose, e.uid.as_str(), e.sequence, e.rule.as_str(), e.place.as_str()), (Purpose::Request, "040000", 2, "FREQ=WEEKLY;COUNT=3", ""));
        assert_eq!(e.title, "Größe, Farbe; und\nmehr und noch viel mehr Text, der nicht in eine Zeile passt");
        assert_eq!(e.organizer, Some(Address { name: "Lindqvist; Nora: X".into(), email: "nora@example.net".into() }));
        assert_eq!(e.people.iter().map(|p| (p.address.name.as_str(), p.answer)).collect::<Vec<_>>(), [("Bob", None), ("", Some(Answer::Yes))]);
    }

    #[test]
    fn understands_times() {
        let times = |event: &str| read(&calendar(event)).map(|e| (e.start, e.end, e.all_day)).unwrap();
        let ten = at("2026-01-05T09:00:00Z");
        for start in ["DTSTART:20260105T090000Z", "DTSTART;TZID=Europe/Berlin:20260105T100000", "DTSTART;TZID=/mozilla.org/20050126_1/Europe/Berlin:20260105T100000"] {
            assert_eq!(times(&format!("{start}\r\nDURATION:P1DT30M")), (ten, ten + 86_400_000 + 1_800_000, false));
        }
        assert_eq!(times("DTSTART:20260105T090000Z"), (ten, ten, false));
        let day = at("2026-01-05T00:00:00Z");
        assert_eq!(times("DTSTART;VALUE=DATE:20260105"), (day, day + 86_400_000, true));
        assert_eq!(times("DTSTART;VALUE=DATE:20260105\r\nDTEND;VALUE=DATE:20260107"), (day, day + 2 * 86_400_000, true));
        assert_eq!(times("DTSTART:20260105T090000Z\r\nDTEND:20250105T090000Z"), (ten, ten, false));
        for odd in ["", "x", "BEGIN:VEVENT", "BEGIN:VCALENDAR\nEND:VCALENDAR", "END:VTIMEZONE\nBEGIN:VTIMEZONE", &calendar("SUMMARY:x"), &calendar("DTSTART:2026"), &calendar("DTSTART:ääääé")] {
            assert_eq!(read(odd), None, "{odd}");
        }
        // The series, and not the day that differs.
        let two = calendar("RECURRENCE-ID:20260112T090000Z\r\nDTSTART:20260112T100000Z").replace("END:VCALENDAR", "BEGIN:VEVENT\r\nDTSTART:20260105T090000Z\r\nEND:VEVENT\r\nEND:VCALENDAR");
        assert_eq!(read(&two).map(|e| (e.start, e.occurrence)), Some((ten, String::new())));
        assert_eq!(read(&calendar("DTSTART:20260105T090000Z\r\nSTATUS:CANCELLED")).unwrap().purpose, Purpose::Cancelled);
    }

    #[test]
    fn answers_an_invitation() {
        let me = Address { name: "Bob \"B\" Ä".into(), email: "bob@example.org".into() };
        let ics = answer(OUTLOOK, &me, Answer::Maybe).unwrap();
        assert!(ics.split("\r\n").all(|l| l.len() <= 75 && !l.contains('\n')) && ics.contains("METHOD:REPLY\r\n"), "{ics}");
        let (sent, got) = (read(OUTLOOK).unwrap(), read(&ics).unwrap());
        assert_eq!(got.people, [Person { address: Address { name: "Bob 'B' Ä".into(), email: "Bob@example.org".into() }, answer: Some(Answer::Maybe) }]);
        assert_eq!((got.purpose, got.start, got.end, &got.uid, got.sequence, &got.title, &got.organizer), (Purpose::Answer, sent.start, sent.end, &sent.uid, 2, &sent.title, &sent.organizer));
        let other = Address { name: String::new(), email: "team@example.org".into() };
        assert_eq!(read(&answer(OUTLOOK, &other, Answer::No).unwrap()).unwrap().people[0].address, other);
    }
}
