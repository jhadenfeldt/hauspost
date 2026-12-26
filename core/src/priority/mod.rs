//! Tells what matters to the user from the rest, on the device.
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
use serde::Deserialize;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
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

/// What the user chose for a conversation. Its meaning stays, but not its text.
pub(crate) struct Choice {
    pub account: i64,
    pub priority: bool,
    pub known: bool,
    pub meaning: Vec<f32>,
}

/// A message whose meaning is known.
pub(crate) struct Understood {
    pub account: i64,
    pub email: String,
    /// How it was judged so far.
    pub priority: bool,
    pub known: bool,
    pub meaning: Vec<f32>,
}

/// How the trial in version 0.6.0 stored choices.
#[derive(Deserialize)]
pub(crate) struct OldChoice {
    pub account: i64,
    pub thread: String,
    pub priority: bool,
    pub known: bool,
    pub meaning: Vec<f32>,
}

const OLD_CHOICES: &str = "choices.json";

/// Hands over what the user chose in the trial, once.
pub(crate) fn take_old_choices(folder: &Path, save: impl FnOnce(Vec<OldChoice>) -> Result<()>) -> Result<()> {
    let file = folder.join(OLD_CHOICES);
    let Ok(stored) = fs::read(&file) else { return Ok(()) };
    let mut old: Vec<OldChoice> = serde_json::from_slice(&stored).unwrap_or_default();
    old.retain(|c| c.meaning.len() == SIZE);
    save(old)?;
    let _ = fs::remove_file(file);
    Ok(())
}

/// Turns a text into numbers for its meaning, always [`SIZE`] of them.
pub trait Reader: Send + Sync {
    fn read(&self, text: &str) -> io::Result<Vec<f32>>;
}

impl Reader for Model {
    fn read(&self, text: &str) -> io::Result<Vec<f32>> {
        Model::read(self, text)
    }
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
const CAUTION: f32 = 16.0;
const HOLD_LEAN: f32 = 1.0;
/// The descriptions count like this many messages for where the middle of all mail is.
const DESCRIPTIONS: f32 = 5.0;
/// How much a choice counts for the other accounts. What matters at work says a little about home.
const ELSEWHERE: f32 = 0.3;
const ROUNDS: usize = 300;
const STEP: f32 = 0.1;

/// The first guess about a message, and what to learn from.
type View = (f32, Vec<f32>);

pub struct Priority {
    model: Box<dyn Reader>,
    priority: Vec<f32>,
    other: Vec<f32>,
}

/// The middle of several texts.
fn between(model: &dyn Reader, texts: &[&str]) -> io::Result<Vec<f32>> {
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
        let opened = Self::with(Box::new(Model::open(&folder.join(PARTS[1].name), &folder.join(PARTS[0].name))?));
        note!("priority model opened ({} ms)", start.elapsed().as_millis());
        opened
    }

    pub fn with(model: Box<dyn Reader>) -> io::Result<Self> {
        let (priority, other) = (between(&*model, &PRIORITY)?, between(&*model, &OTHER)?);
        Ok(Self { model, priority, other })
    }

    pub(crate) fn text(sender: &str, subject: &str, preview: &str) -> String {
        format!("query: {sender}: {subject}\n{preview}")
    }

    /// Reads several at the same time.
    pub fn read(&self, texts: &[String]) -> io::Result<Vec<Vec<f32>>> {
        // Phones have a few fast cores. The others would only slow these down.
        let share = texts.len().div_ceil(std::thread::available_parallelism().map_or(1, |n| n.get().min(4))).max(1);
        let model = &*self.model;
        let read: Vec<io::Result<Vec<Vec<f32>>>> = std::thread::scope(|scope| {
            let parts: Vec<_> = texts.chunks(share).map(|part| scope.spawn(move || part.iter().map(|t| model.read(t)).collect())).collect();
            parts.into_iter().map(|p| p.join().unwrap_or_else(|_| Err(io::Error::other("reading failed")))).collect()
        });
        let mut found = Vec::with_capacity(texts.len());
        for part in read {
            found.extend(part?);
        }
        Ok(found)
    }

    /// The first guess, and what to learn from, seen from the middle of the user's mail. All texts lie
    /// in much the same direction, so without that, a single choice would drag everything along.
    fn view(&self, meaning: &[f32], known: bool, middle: &[f32]) -> View {
        let first = (dot(meaning, &self.priority) - dot(meaning, &self.other) - MIDDLE) * TRUST + if known { KNOWN } else { 0.0 };
        let mut from_middle: Vec<f32> = meaning.iter().zip(middle).map(|(x, m)| (x - m) * SPREAD).collect();
        // The first guess covers the way from one description to the other. Otherwise, wanting two invoices
        // in Priority would also teach that questions do not matter.
        let way: Vec<f32> = self.priority.iter().zip(&self.other).map(|(a, b)| a - b).collect();
        let along = dot(&from_middle, &way) / dot(&way, &way).max(f32::EPSILON);
        from_middle.iter_mut().zip(&way).for_each(|(x, w)| *x -= along * w);
        (first, from_middle)
    }

    /// The middle of this mail. The descriptions help while there is little of it.
    fn middle<'a>(&self, mail: impl Iterator<Item = &'a [f32]>) -> Vec<f32> {
        let mut count = DESCRIPTIONS;
        let mut sum: Vec<f32> = self.priority.iter().zip(&self.other).map(|(a, b)| (a + b) / 2.0 * DESCRIPTIONS).collect();
        for meaning in mail {
            count += 1.0;
            sum.iter_mut().zip(meaning).for_each(|(sum, x)| *sum += x);
        }
        sum.iter().map(|sum| sum / count).collect()
    }

    /// Whether each message matters. Every account learns most from the choices made in it.
    pub(crate) fn judge(&self, choices: &[Choice], mail: &[Understood]) -> Vec<bool> {
        let middle = self.middle(mail.iter().map(|m| &*m.meaning).chain(choices.iter().map(|c| &*c.meaning)));
        let views: Vec<_> = choices.iter().map(|c| self.view(&c.meaning, c.known, &middle)).collect();
        let mut learned: HashMap<i64, (f32, Vec<f32>)> = HashMap::new();
        mail.iter().map(|m| {
            let (lean, weights) = learned.entry(m.account).or_insert_with(|| {
                let counts = |c: &Choice| if c.account == m.account { 1.0 } else { ELSEWHERE };
                learn(&choices.iter().zip(&views).map(|(c, view)| (view, c.priority, counts(c))).collect::<Vec<_>>())
            });
            let (first, x) = self.view(&m.meaning, m.known, &middle);
            first + *lean + dot(&x, weights) > 0.0
        }).collect()
    }
}

/// Logistic regression that starts from the first guess, so a few choices already change something.
/// Each choice comes with how much it counts.
fn learn(chosen: &[(&View, bool, f32)]) -> (f32, Vec<f32>) {
    let (mut lean, mut weights) = (0.0, vec![0.0; SIZE]);
    if chosen.is_empty() {
        return (lean, weights);
    }
    let share = 1.0 / (chosen.iter().map(|(.., counts)| counts).sum::<f32>() + CAUTION);
    for _ in 0..ROUNDS {
        let (mut turn, mut slope) = (0.0, weights.iter().map(|w| w * HOLD).collect::<Vec<f32>>());
        for ((first, x), yes, counts) in chosen {
            let off = (chance(first + lean + dot(x, &weights)) - f32::from(u8::from(*yes))) * counts * share;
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
    use std::path::PathBuf;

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
        let model = Model::open(&folder.join(PARTS[1].name), &folder.join(PARTS[0].name)).unwrap();
        // Made with Hugging Face's own tokenizer and the ONNX runtime.
        let expected: &[(&str, &[u32], &[f32])] = include!("expected.in");
        for (text, pieces, start) in expected {
            assert_eq!(model.pieces(text), *pieces, "{text}");
            let read = model.read(text).unwrap();
            let closeness = dot(&read[..8], start) / (dot(&read[..8], &read[..8]) * dot(start, start)).sqrt();
            assert!(closeness > 0.99, "{text}: {closeness}");
        }
    }

    /// How often it is right about mail it did not learn from.
    #[test]
    fn learns_what_matters() {
        let Some(folder) = folder() else { return };
        let p = Priority::open(&folder).unwrap();
        let (yes, texts): (Vec<bool>, Vec<String>) = include_str!("mails.tsv").lines().map(|line| {
            let [priority, sender, subject, preview] = line.split('\t').collect::<Vec<_>>().try_into().unwrap();
            (priority == "1", Priority::text(sender, subject, preview))
        }).unzip();
        let read = p.read(&texts).unwrap();
        let middle = p.middle(read.iter().map(|m| &**m));
        let views: Vec<(View, bool)> = read.iter().map(|m| p.view(m, false, &middle)).zip(yes).collect();
        let right = |learned: &[(View, bool)], asked: &[(View, bool)]| {
            let (lean, weights) = learn(&learned.iter().map(|(view, yes)| (view, *yes, 1.0)).collect::<Vec<_>>());
            asked.iter().filter(|((first, x), yes)| (first + lean + dot(x, &weights) > 0.0) == *yes).count() as f32 / asked.len() as f32
        };
        let mut seed = 7u64;
        let mut results = vec![right(&[], &views)];
        for count in [1, 4, 8, 16, 32] {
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
        println!("right after learning from 0, 1, 4, 8, 16 and 32: {results:.2?}");
        // Never worse for having learned something.
        assert!(results[0] > 0.7 && results[1] > 0.7 && results[2] > 0.75 && results[4] > 0.8 && results[5] > 0.88, "{results:?}");
    }
}
