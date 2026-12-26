//! Turns text into numbers that are close for texts with a similar meaning.
//!
//! This is `multilingual-e5-small`, a BERT with 12 layers. Running it takes little code, which
//! saves a library of many megabytes. Four fifths of the file are the table of word pieces. That
//! one stays on disk, and only the rows that a text needs are read.

use super::file::Tables;
use super::words::Words;
use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;

pub const SIZE: usize = 384;
const INNER: usize = 1536;
const HEADS: usize = 12;
const LAYERS: usize = 12;
/// Enough for the sender, subject and preview.
const MOST_PIECES: usize = 128;
const WORD_TABLE: &str = "embeddings.word_embeddings.weight";
const WORD_PIECES: usize = 250_037;

/// A matrix product in whole numbers, and what is added to it.
struct Dense {
    /// One row for each result.
    weights: Vec<i8>,
    inputs: usize,
    scale: f32,
    bias: Vec<f32>,
}

struct Norm {
    weight: Vec<f32>,
    bias: Vec<f32>,
}

struct Layer {
    query: Dense,
    key: Dense,
    value: Dense,
    joined: Dense,
    joined_norm: Norm,
    wide: Dense,
    narrow: Dense,
    narrow_norm: Norm,
}

pub struct Model {
    words: Words,
    /// The model, open at the table of word pieces.
    file: File,
    word_table: u64,
    word_scale: (f32, u8),
    /// For each place in a text.
    places: Vec<f32>,
    norm: Norm,
    layers: Vec<Layer>,
}

impl Dense {
    fn open(t: &mut Tables, matrix: &str, bias: &str, inputs: usize, outputs: usize) -> io::Result<Self> {
        let stored = t.bytes(&format!("{matrix}_quantized"), inputs * outputs)?;
        let mut weights = vec![0; stored.len()];
        for (i, row) in stored.chunks_exact(outputs).enumerate() {
            row.iter().enumerate().for_each(|(o, w)| weights[o * inputs + i] = *w as i8);
        }
        Ok(Self { weights, inputs, scale: t.scale(matrix)?.0, bias: t.floats(bias, outputs)? })
    }

    fn run(&self, input: &[f32]) -> Vec<f32> {
        let (low, high) = input.iter().fold((0f32, 0f32), |(low, high), x| (low.min(*x), high.max(*x)));
        let step = ((high - low) / 255.0).max(f32::MIN_POSITIVE);
        let zero = (-low / step).round();
        let whole: Vec<i16> = input.iter().map(|x| ((x / step).round_ties_even() + zero).clamp(0.0, 255.0) as i16 - zero as i16).collect();
        let mut out = Vec::with_capacity(input.len() / self.inputs * self.bias.len());
        for row in whole.chunks_exact(self.inputs) {
            for (weights, bias) in self.weights.chunks_exact(self.inputs).zip(&self.bias) {
                let sum: i32 = row.iter().zip(weights).map(|(x, w)| i32::from(*x) * i32::from(*w)).sum();
                out.push(sum as f32 * step * self.scale + bias);
            }
        }
        out
    }
}

impl Norm {
    fn open(t: &mut Tables, name: &str) -> io::Result<Self> {
        Ok(Self { weight: t.floats(&format!("{name}.LayerNorm.weight"), SIZE)?, bias: t.floats(&format!("{name}.LayerNorm.bias"), SIZE)? })
    }

    fn run(&self, x: &mut [f32]) {
        for row in x.as_chunks_mut::<SIZE>().0 {
            let mean = row.iter().sum::<f32>() / SIZE as f32;
            let spread = (row.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / SIZE as f32 + 1e-12).sqrt();
            row.iter_mut().zip(self.weight.iter().zip(&self.bias)).for_each(|(x, (w, b))| *x = (*x - mean) / spread * w + b);
        }
    }
}

/// GELU, with a formula for the error function that is off by less than 0.0000002.
fn bend(x: f32) -> f32 {
    let z = (x / std::f32::consts::SQRT_2).abs();
    let p = [0.000_043_063_8, 0.000_276_567_2, 0.000_152_014_3, 0.009_270_527, 0.042_282_01, 0.070_523_08].iter().fold(0.0, |sum, c| (sum + c) * z) + 1.0;
    let erf = 1.0 - 1.0 / p.powi(16);
    0.5 * x * (1.0 + if x < 0.0 { -erf } else { erf })
}

impl Layer {
    fn run(&self, x: &mut [f32]) {
        const PART: usize = SIZE / HEADS;
        let (query, key, value) = (self.query.run(x), self.key.run(x), self.value.run(x));
        let mut seen = vec![0.0; x.len()];
        let mut shares = vec![0.0; x.len() / SIZE];
        for head in 0..HEADS {
            let part = |row: usize| row * SIZE + head * PART..row * SIZE + (head + 1) * PART;
            for row in 0..shares.len() {
                for (other, share) in shares.iter_mut().enumerate() {
                    let sum: f32 = query[part(row)].iter().zip(&key[part(other)]).map(|(a, b)| a * b).sum();
                    *share = sum / (PART as f32).sqrt();
                }
                let most = shares.iter().copied().fold(f32::MIN, f32::max);
                shares.iter_mut().for_each(|s| *s = (*s - most).exp());
                let total: f32 = shares.iter().sum();
                for (other, share) in shares.iter().enumerate() {
                    seen[part(row)].iter_mut().zip(&value[part(other)]).for_each(|(sum, v)| *sum += share / total * v);
                }
            }
        }
        add(x, &self.joined.run(&seen));
        self.joined_norm.run(x);
        let mut wide = self.wide.run(x);
        wide.iter_mut().for_each(|x| *x = bend(*x));
        add(x, &self.narrow.run(&wide));
        self.narrow_norm.run(x);
    }
}

fn add(x: &mut [f32], more: &[f32]) {
    x.iter_mut().zip(more).for_each(|(x, more)| *x += more);
}

impl Model {
    pub fn open(model: &Path, words: &Path) -> io::Result<Self> {
        let words = Words::open(words)?;
        let mut t = Tables::open(model)?;
        // The export gave the matrices numbers, which go up from layer to layer.
        let mut matrices: Vec<(u32, String)> = t.names()
            .filter_map(|n| n.strip_suffix("_quantized"))
            .filter_map(|n| Some((n.strip_prefix("onnx::MatMul_")?.parse().ok()?, n.to_string())))
            .collect();
        matrices.sort_unstable();
        let mut matrices = matrices.into_iter().map(|(_, name)| name);
        let mut layers = Vec::new();
        for n in 0..LAYERS {
            let at = |name: &str| format!("encoder.layer.{n}.{name}");
            let mut dense = |t: &mut Tables, bias: &str, inputs, outputs| {
                Dense::open(t, &matrices.next().unwrap_or_default(), &at(&format!("{bias}.bias")), inputs, outputs)
            };
            layers.push(Layer {
                query: dense(&mut t, "attention.self.query", SIZE, SIZE)?,
                key: dense(&mut t, "attention.self.key", SIZE, SIZE)?,
                value: dense(&mut t, "attention.self.value", SIZE, SIZE)?,
                joined: dense(&mut t, "attention.output.dense", SIZE, SIZE)?,
                wide: dense(&mut t, "intermediate.dense", SIZE, INNER)?,
                narrow: dense(&mut t, "output.dense", INNER, SIZE)?,
                joined_norm: Norm::open(&mut t, &at("attention.output"))?,
                narrow_norm: Norm::open(&mut t, &at("output"))?,
            });
        }
        let norm = Norm::open(&mut t, "embeddings")?;
        let mut table = |name: &str, rows: usize| -> io::Result<Vec<f32>> {
            let (scale, zero) = t.scale(name)?;
            Ok(numbers(&t.bytes(&format!("{name}_quantized"), rows * SIZE)?, scale, zero).collect())
        };
        let mut places = table("embeddings.position_embeddings.weight", 512)?;
        let kind = table("embeddings.token_type_embeddings.weight", 2)?;
        places.truncate(MOST_PIECES * SIZE);
        places.as_chunks_mut::<SIZE>().0.iter_mut().for_each(|row| add(row, &kind[..SIZE]));
        let word_scale = t.scale(WORD_TABLE)?;
        let word_table = t.start(&format!("{WORD_TABLE}_quantized"), WORD_PIECES * SIZE)?;
        Ok(Self { words, file: File::open(model)?, word_table, word_scale, places, norm, layers })
    }

    /// The meaning of a text, as a direction: its length is 1.
    pub fn read(&self, text: &str) -> io::Result<Vec<f32>> {
        let ids = self.words.split(text, MOST_PIECES);
        let mut x = Vec::with_capacity(ids.len() * SIZE);
        for id in &ids {
            let mut row = [0; SIZE];
            self.file.read_exact_at(&mut row, self.word_table + u64::from(*id) * SIZE as u64)?;
            x.extend(numbers(&row, self.word_scale.0, self.word_scale.1));
        }
        add(&mut x, &self.places);
        self.norm.run(&mut x);
        self.layers.iter().for_each(|layer| layer.run(&mut x));
        let mut meaning = vec![0.0; SIZE];
        x.as_chunks::<SIZE>().0.iter().for_each(|row| add(&mut meaning, row));
        let length = meaning.iter().map(|x| x * x).sum::<f32>().sqrt();
        meaning.iter_mut().for_each(|x| *x /= length);
        Ok(meaning)
    }

    #[cfg(test)]
    pub fn pieces(&self, text: &str) -> Vec<u32> {
        self.words.split(text, MOST_PIECES)
    }
}

fn numbers(stored: &[u8], scale: f32, zero: u8) -> impl Iterator<Item = f32> {
    stored.iter().map(move |b| (i32::from(*b) - i32::from(zero)) as f32 * scale)
}
