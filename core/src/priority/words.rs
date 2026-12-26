//! Splits text into the pieces the model knows, the way SentencePiece does.

use std::io;
use std::path::Path;
use unicode_normalization::UnicodeNormalization;

const START: u32 = 0;
const END: u32 = 2;
const UNKNOWN: u32 = 3;

struct Piece {
    start: u32,
    length: u16,
    id: u32,
    score: f32,
}

pub struct Words {
    text: Vec<u8>,
    /// Sorted by their text.
    pieces: Vec<Piece>,
    unknown_score: f32,
}

impl Words {
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut all: Vec<(u32, (Vec<u8>, f32))> = (0..).zip(super::file::pieces(path)?).skip(3).collect(); // three with other meanings
        all.sort_unstable_by(|(_, (a, _)), (_, (b, _))| a.cmp(b));
        let unknown_score = all.iter().map(|(_, (_, score))| *score).fold(0.0, f32::min) - 10.0;
        let (mut text, mut pieces) = (Vec::new(), Vec::with_capacity(all.len()));
        for (n, (piece, score)) in all {
            // The model puts one more special piece in front.
            pieces.push(Piece { start: text.len() as u32, length: piece.len() as u16, id: n + 1, score });
            text.extend(piece);
        }
        Ok(Self { text, pieces, unknown_score })
    }

    fn piece(&self, p: &Piece) -> &[u8] {
        &self.text[p.start as usize..][..p.length as usize]
    }

    /// At most `most` numbers, with those for the start and the end.
    pub fn split(&self, text: &str, most: usize) -> Vec<u32> {
        let clean = text.chars().filter_map(|c| match c {
            c if c.is_whitespace() => Some(' '),
            '\u{200b}'..='\u{200f}' | '\u{2028}' | '\u{2029}' | '\u{feff}' | '\u{fffd}' => Some(' '),
            c if c.is_control() => None,
            c => Some(c),
        });
        let clean: String = clean.nfkc().collect();
        let mut ids = vec![START];
        for word in clean.split_whitespace() {
            self.word(&format!("▁{word}"), &mut ids);
            if ids.len() >= most {
                break;
            }
        }
        ids.truncate(most - 1);
        ids.push(END);
        ids
    }

    /// Finds the most likely way to put a word together.
    fn word(&self, word: &str, ids: &mut Vec<u32>) {
        let bytes = word.as_bytes();
        // For each place in the word: the best score up to there, and the last piece on the way.
        let mut best: Vec<Option<(f32, usize, u32)>> = vec![None; bytes.len() + 1];
        best[0] = Some((0.0, 0, UNKNOWN));
        for (start, first) in word.char_indices() {
            let Some((so_far, ..)) = best[start] else { continue };
            let mut offer = |end: usize, score: f32, id: u32| {
                if best[end].is_none_or(|(known, ..)| so_far + score > known) {
                    best[end] = Some((so_far + score, start, id));
                }
            };
            let mut left = &self.pieces[..];
            let mut single = false;
            for (at, c) in word[start..].char_indices() {
                let wanted = &bytes[start..start + at + c.len_utf8()];
                let from = left.partition_point(|p| self.piece(p) < wanted);
                let length = left[from..].partition_point(|p| self.piece(p).starts_with(wanted));
                left = &left[from..from + length];
                let Some(p) = left.first() else { break };
                if self.piece(p) == wanted {
                    offer(start + wanted.len(), p.score, p.id);
                    single |= at == 0;
                }
            }
            if !single {
                offer(start + first.len_utf8(), self.unknown_score, UNKNOWN);
            }
        }
        let (mut end, before) = (bytes.len(), ids.len());
        while end > 0 {
            let (_, start, id) = best[end].expect("every character can be reached");
            // Unknown characters in a row count as one.
            if id != UNKNOWN || ids.len() == before || ids.last() != Some(&UNKNOWN) {
                ids.push(id);
            }
            end = start;
        }
        ids[before..].reverse();
    }
}
