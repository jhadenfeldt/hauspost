//! Tells what matters to the user from the rest, on the device. A trial: the inbox does not use it yet.
//!
//! A small language model turns each message into numbers for its meaning. What the user chose for
//! other messages then says on which side a new one belongs.

mod file;
mod model;
mod words;

use crate::log::note;
use crate::{Error, Result};
use aws_lc_rs::digest;
use model::{Model, SIZE};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct Part {
    name: &'static str,
    url: &'static str,
    size: u64,
    sha256: &'static str,
}

/// Fixed versions, so that nobody can put another model in their place.
const PARTS: [Part; 2] = [
    Part {
        name: "sentencepiece.bpe.model",
        url: "https://huggingface.co/intfloat/multilingual-e5-small/resolve/614241f622f53c4eeff9890bdc4f31cfecc418b3/sentencepiece.bpe.model",
        size: 5_069_051,
        sha256: "cfc8146abe2a0488e9e2a0c56de7952f7c11ab059eca145a0a727afce0db2865",
    },
    Part {
        name: "model_int8.onnx",
        url: "https://huggingface.co/Xenova/multilingual-e5-small/resolve/761b726dd34fb83930e26aab4e9ac3899aa1fa78/onnx/model_int8.onnx",
        size: 118_054_593,
        sha256: "4d24e2bc01a447951524466ef533e52944bf48509e6552810bcee1a2711cb02c",
    },
];

pub const DOWNLOAD_SIZE: u64 = PARTS[0].size + PARTS[1].size;

/// How much is here already. Everything, when it is [`DOWNLOAD_SIZE`].
pub fn downloaded(folder: &Path) -> u64 {
    let size = |name: String| fs::metadata(folder.join(name)).map_or(0, |m| m.len());
    PARTS.iter().map(|p| if size(p.name.into()) == p.size { p.size } else { size(format!("{}.part", p.name)).min(p.size - 1) }).sum()
}

pub fn download(folder: &Path) -> Result<()> {
    let start = Instant::now();
    let result = PARTS.iter().try_for_each(|p| fetch(folder, p));
    note!("download of the priority model: {} ({} ms)", crate::log::went(&result), start.elapsed().as_millis());
    result
}

fn fetch(folder: &Path, part: &Part) -> Result<()> {
    let (done, path) = (folder.join(part.name), folder.join(format!("{}.part", part.name)));
    if fs::metadata(&done).is_ok_and(|m| m.len() == part.size) {
        return Ok(());
    }
    let offline = |e: &dyn std::fmt::Display| Error::Offline(e.to_string());
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(1800)))
        .user_agent("Hauspost")
        .build()
        .into();
    let mut answer = agent.get(part.url).call().map_err(|e| offline(&e))?;
    fs::create_dir_all(folder).map_err(|e| offline(&e))?;
    let mut file = File::create(&path).map_err(|e| offline(&e))?;
    let mut from = answer.body_mut().with_config().limit(part.size + 1).reader();
    let mut sum = digest::Context::new(&digest::SHA256);
    let mut block = vec![0; 64 * 1024];
    loop {
        let n = from.read(&mut block).map_err(|e| offline(&e))?;
        if n == 0 {
            break;
        }
        sum.update(&block[..n]);
        file.write_all(&block[..n]).map_err(|e| offline(&e))?;
    }
    let sum: String = sum.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect();
    if sum != part.sha256 {
        let _ = fs::remove_file(&path);
        return Err(Error::Protocol("the downloaded model is not the expected one".into()));
    }
    file.sync_all().and_then(|()| fs::rename(&path, &done)).map_err(|e| offline(&e))
}

pub fn remove(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

pub struct Mail {
    pub account: i64,
    pub thread: String,
    pub sender: String,
    pub subject: String,
    pub preview: String,
    /// The user has written to this person.
    pub known: bool,
}

/// What the user chose for a message. Its meaning stays, but not its text.
#[derive(Serialize, Deserialize)]
struct Choice {
    account: i64,
    thread: String,
    priority: bool,
    known: bool,
    meaning: Vec<f32>,
}

const MOST_CHOICES: usize = 300;

pub struct Sorted {
    pub priority: bool,
    /// The user decided it.
    pub chosen: bool,
}

/// Describe both sides, for as long as there is little to learn from. In two languages, because
/// the model puts texts of the same language a little closer together.
const PRIORITY: [&str; 3] = [
    "query: A person writes to me personally, asks me something or needs me to act soon.",
    "query: Bitte antworte mir. Ich brauche deine Hilfe.",
    "query: Please reply. I need you to do something soon.",
];
const OTHER: [&str; 2] = [
    "query: Automatic notice, newsletter, receipt, advertising or offer. Nothing to do.",
    "query: Newsletter, Werbung oder automatische Mitteilung. Nichts zu tun.",
];
/// How much the descriptions count, and where the middle is. Tried out on the invented mail in `mails.tsv`.
const TRUST: f32 = 40.0;
const MIDDLE: f32 = 0.003;
/// How much it counts that the user wrote to the sender before.
const KNOWN: f32 = 1.5;
/// How far apart the meanings are for learning, and how strongly it stays with what it knew before.
const SPREAD: f32 = 12.0;
const HOLD: f32 = 0.02;
/// Counts like this many choices that agree with the first guess, so that a few do not change too much.
const CAUTION: f32 = 8.0;
const HOLD_LEAN: f32 = 0.1;
const ROUNDS: usize = 300;
const STEP: f32 = 0.1;

pub struct Priority {
    model: Model,
    /// What was read before, by text.
    read: HashMap<String, Vec<f32>>,
    priority: Vec<f32>,
    other: Vec<f32>,
    choices: Vec<Choice>,
    file: PathBuf,
}

/// The middle of several texts.
fn between(model: &Model, texts: &[&str]) -> io::Result<Vec<f32>> {
    let mut sum = vec![0.0; SIZE];
    for text in texts {
        sum.iter_mut().zip(model.read(text)?).for_each(|(sum, x)| *sum += x / texts.len() as f32);
    }
    Ok(sum)
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn chance(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

impl Priority {
    pub fn open(folder: &Path) -> io::Result<Self> {
        let start = Instant::now();
        let model = Model::open(&folder.join(PARTS[1].name), &folder.join(PARTS[0].name))?;
        let (priority, other) = (between(&model, &PRIORITY)?, between(&model, &OTHER)?);
        let file = folder.join("choices.json");
        let choices = fs::read(&file).ok().and_then(|f| serde_json::from_slice(&f).ok()).unwrap_or_default();
        note!("priority model opened ({} ms)", start.elapsed().as_millis());
        Ok(Self { model, read: HashMap::new(), priority, other, choices, file })
    }

    /// Reads those that are new here, several at the same time.
    fn meanings(&mut self, mail: &[Mail]) -> io::Result<Vec<Vec<f32>>> {
        let texts: Vec<String> = mail.iter().map(|m| format!("query: {}: {}\n{}", m.sender, m.subject, m.preview)).collect();
        let mut new: Vec<&String> = texts.iter().filter(|t| !self.read.contains_key(*t)).collect();
        new.sort_unstable();
        new.dedup();
        // Phones have a few fast cores. The others would only slow these down.
        let share = new.len().div_ceil(std::thread::available_parallelism().map_or(1, |n| n.get().min(4))).max(1);
        let model = &self.model;
        let read: Vec<io::Result<Vec<Vec<f32>>>> = std::thread::scope(|scope| {
            let parts: Vec<_> = new.chunks(share).map(|part| scope.spawn(move || part.iter().map(|t| model.read(t)).collect())).collect();
            parts.into_iter().map(|p| p.join().unwrap_or_else(|_| Err(io::Error::other("reading failed")))).collect()
        });
        let mut found = Vec::with_capacity(new.len());
        for part in read {
            found.extend(part?);
        }
        let found: Vec<(String, Vec<f32>)> = new.into_iter().cloned().zip(found).collect();
        self.read.extend(found);
        Ok(texts.iter().map(|t| self.read[t].clone()).collect())
    }

    /// The first guess, and what to learn from.
    fn view(&self, meaning: &[f32], known: bool) -> (f32, Vec<f32>) {
        let first = (dot(meaning, &self.priority) - dot(meaning, &self.other) - MIDDLE) * TRUST + if known { KNOWN } else { 0.0 };
        // Seen from between the two descriptions, because all texts lie in much the same direction.
        let from_middle = meaning.iter().zip(self.priority.iter().zip(&self.other)).map(|(x, (a, b))| (x - (a + b) / 2.0) * SPREAD);
        (first, from_middle.collect())
    }

    pub fn sort(&mut self, mail: &[Mail]) -> io::Result<Vec<Sorted>> {
        let meanings = self.meanings(mail)?;
        let views: Vec<_> = self.choices.iter().map(|c| (self.view(&c.meaning, c.known), c.priority)).collect();
        let (lean, weights) = learn(&views);
        Ok(mail.iter().zip(meanings).map(|(m, meaning)| {
            if let Some(c) = self.choices.iter().find(|c| c.account == m.account && c.thread == m.thread) {
                return Sorted { priority: c.priority, chosen: true };
            }
            let (first, x) = self.view(&meaning, m.known);
            Sorted { priority: first + lean + dot(&x, &weights) > 0.0, chosen: false }
        }).collect())
    }

    /// Learns where the user wants a message.
    pub fn choose(&mut self, mail: &Mail, priority: bool) -> io::Result<()> {
        let meaning = self.meanings(std::slice::from_ref(mail))?.remove(0);
        self.choices.retain(|c| c.account != mail.account || c.thread != mail.thread);
        self.choices.push(Choice { account: mail.account, thread: mail.thread.clone(), priority, known: mail.known, meaning });
        let old = self.choices.len().saturating_sub(MOST_CHOICES);
        self.choices.drain(..old);
        let new = self.file.with_extension("new");
        fs::write(&new, serde_json::to_vec(&self.choices)?)?;
        fs::rename(new, &self.file)
    }
}

/// Logistic regression that starts from the first guess, so a few choices already change something.
fn learn(chosen: &[((f32, Vec<f32>), bool)]) -> (f32, Vec<f32>) {
    let (mut lean, mut weights) = (0.0, vec![0.0; SIZE]);
    if chosen.is_empty() {
        return (lean, weights);
    }
    let share = 1.0 / (chosen.len() as f32 + CAUTION);
    for _ in 0..ROUNDS {
        let (mut turn, mut slope) = (0.0, weights.iter().map(|w| w * HOLD).collect::<Vec<f32>>());
        for ((first, x), yes) in chosen {
            let off = (chance(first + lean + dot(x, &weights)) - f32::from(u8::from(*yes))) * share;
            turn += off;
            slope.iter_mut().zip(x).for_each(|(s, x)| *s += off * x);
        }
        lean -= (turn + lean * HOLD_LEAN) * STEP;
        weights.iter_mut().zip(&slope).for_each(|(w, s)| *w -= s * STEP);
    }
    (lean, weights)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Set HAUSPOST_MODEL to a folder, or these tests do nothing. The model is downloaded into it once.
    fn folder() -> Option<PathBuf> {
        static ONCE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let folder = PathBuf::from(std::env::var("HAUSPOST_MODEL").ok()?);
        let _one = ONCE.lock().unwrap();
        download(&folder).unwrap();
        assert_eq!(downloaded(&folder), DOWNLOAD_SIZE);
        Some(folder)
    }

    #[test]
    fn reads_like_the_original() {
        let Some(folder) = folder() else { return };
        let p = Priority::open(&folder).unwrap();
        // Made with Hugging Face's own tokenizer and the ONNX runtime.
        let expected: &[(&str, &[u32], &[f32])] = include!("expected.in");
        for (text, pieces, start) in expected {
            assert_eq!(p.model.pieces(text), *pieces, "{text}");
            let read = p.model.read(text).unwrap();
            let closeness = dot(&read[..8], start) / (dot(&read[..8], &read[..8]) * dot(start, start)).sqrt();
            assert!(closeness > 0.99, "{text}: {closeness}");
        }
    }

    /// How often it is right about mail it did not learn from.
    #[test]
    fn learns_what_matters() {
        let Some(folder) = folder() else { return };
        let mut p = Priority::open(&folder).unwrap();
        let mail: Vec<(bool, Mail)> = include_str!("mails.tsv").lines().zip(0..).map(|(line, n)| {
            let [priority, sender, subject, preview] = line.split('\t').collect::<Vec<_>>().try_into().unwrap();
            let text = |s: &str| s.to_string();
            (priority == "1", Mail { account: 1, thread: format!("{n}"), sender: text(sender), subject: text(subject), preview: text(preview), known: false })
        }).collect();
        let (yes, mail): (Vec<bool>, Vec<Mail>) = mail.into_iter().unzip();
        let views: Vec<_> = p.meanings(&mail).unwrap().iter().map(|m| p.view(m, false)).zip(yes).collect();
        let right = |learned: &[_], asked: &[((f32, Vec<f32>), bool)]| {
            let (lean, weights) = learn(learned);
            asked.iter().filter(|((first, x), yes)| (first + lean + dot(x, &weights) > 0.0) == *yes).count() as f32 / asked.len() as f32
        };
        let mut seed = 7u64;
        let mut results = vec![right(&[], &views)];
        for count in [4, 8, 16, 32] {
            let mut sum = 0.0;
            for _ in 0..40 {
                let mut mixed = views.clone();
                for i in (1..mixed.len()).rev() {
                    seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                    mixed.swap(i, (seed >> 33) as usize % (i + 1));
                }
                sum += right(&mixed[..count], &mixed[count..]);
            }
            results.push(sum / 40.0);
        }
        println!("right after learning from 0, 4, 8, 16 and 32: {results:.2?}");
        assert!(results[0] > 0.7 && results[3] > 0.8 && results[4] > 0.85, "{results:?}");
    }
}
