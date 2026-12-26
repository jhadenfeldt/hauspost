//! Reads the two files of the model. Both are Protocol Buffers, of which only a few fields matter.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

fn broken(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("the model is damaged: {what}"))
}

/// One field: its number, and a value or the length of what follows.
struct Field {
    number: u64,
    wire: u64,
    value: u64,
}

struct Reader(BufReader<File>);

impl Reader {
    fn at(&mut self) -> io::Result<u64> {
        self.0.stream_position()
    }

    fn varint(&mut self) -> io::Result<u64> {
        let (mut value, mut shift) = (0, 0);
        loop {
            let mut byte = [0];
            self.0.read_exact(&mut byte)?;
            value |= u64::from(byte[0] & 127) << shift;
            shift += 7;
            if byte[0] < 128 {
                return Ok(value);
            }
            if shift > 63 {
                return Err(broken("a number"));
            }
        }
    }

    fn field(&mut self) -> io::Result<Field> {
        let key = self.varint()?;
        let wire = key & 7;
        let value = match wire {
            0 | 2 => self.varint()?,
            1 => self.fixed::<8>().map(u64::from_le_bytes)?,
            5 => self.fixed::<4>().map(u32::from_le_bytes)?.into(),
            _ => return Err(broken("a field")),
        };
        Ok(Field { number: key >> 3, wire, value })
    }

    fn fixed<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut bytes = [0; N];
        self.0.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    fn bytes(&mut self, length: u64) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        (&mut self.0).take(length).read_to_end(&mut bytes)?;
        if bytes.len() as u64 == length { Ok(bytes) } else { Err(broken("it ends too early")) }
    }

    fn skip(&mut self, field: &Field) -> io::Result<()> {
        if field.wire == 2 { self.0.seek_relative(i64::try_from(field.value).map_err(|_| broken("a length"))?) } else { Ok(()) }
    }
}

/// Where a table of numbers is in the file.
#[derive(Clone, Default)]
struct Place {
    start: u64,
    length: u64,
    /// Single numbers can be in the table itself.
    inline: Vec<u8>,
}

/// The tables of an ONNX file. They are read when asked for, because one is almost all of it.
pub struct Tables {
    file: Reader,
    places: HashMap<String, Place>,
}

impl Tables {
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut file = Reader(BufReader::new(File::open(path)?));
        let end = file.0.get_ref().metadata()?.len();
        let mut places = HashMap::new();
        while file.at()? < end {
            let model = file.field()?;
            if model.number != 7 {
                file.skip(&model)?;
                continue;
            }
            let end = file.at()? + model.value;
            while file.at()? < end {
                let graph = file.field()?;
                if graph.number != 5 || graph.wire != 2 {
                    file.skip(&graph)?;
                    continue;
                }
                let end = file.at()? + graph.value;
                let (mut name, mut place) = (String::new(), Place::default());
                while file.at()? < end {
                    let field = file.field()?;
                    match (field.number, field.wire) {
                        (8, 2) => name = String::from_utf8(file.bytes(field.value)?).map_err(|_| broken("a name"))?,
                        (9, 2) => {
                            place.start = file.at()?;
                            place.length = field.value;
                            file.skip(&field)?;
                        }
                        (4, 2) => place.inline = file.bytes(field.value)?,
                        (4, 5) => place.inline.extend((field.value as u32).to_le_bytes()),
                        (5, 2) => {
                            let end = file.at()? + field.value;
                            while file.at()? < end {
                                place.inline.push(file.varint()? as u8); // there are only small ones
                            }
                        }
                        (5, 0) => place.inline = vec![field.value as u8],
                        _ => file.skip(&field)?,
                    }
                }
                places.insert(name, place);
            }
        }
        Ok(Self { file, places })
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.places.keys().map(String::as_str)
    }

    /// Where a table starts in the file, when it is as long as it should be.
    pub fn start(&self, name: &str, length: usize) -> io::Result<u64> {
        self.places.get(name).filter(|p| p.length == length as u64).map(|p| p.start).ok_or_else(|| broken(name))
    }

    fn part(&mut self, name: &str, length: usize) -> io::Result<Vec<u8>> {
        let place = self.places.get(name).ok_or_else(|| broken(name))?;
        let start = place.start;
        self.file.0.seek(SeekFrom::Start(start))?;
        self.file.bytes(length as u64)
    }

    fn all(&mut self, name: &str) -> io::Result<Vec<u8>> {
        let place = self.places.get(name).ok_or_else(|| broken(name))?.clone();
        if place.length == 0 { Ok(place.inline) } else { self.part(name, place.length as usize) }
    }

    pub fn bytes(&mut self, name: &str, length: usize) -> io::Result<Vec<u8>> {
        let all = self.all(name)?;
        if all.len() == length { Ok(all) } else { Err(broken(name)) }
    }

    pub fn floats(&mut self, name: &str, count: usize) -> io::Result<Vec<f32>> {
        let all = self.bytes(name, count * 4)?;
        Ok(all.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect())
    }

    /// What a table must be multiplied with, and which number stands for zero.
    pub fn scale(&mut self, name: &str) -> io::Result<(f32, u8)> {
        let scale = self.floats(&format!("{name}_scale"), 1)?[0];
        let zero = self.bytes(&format!("{name}_zero_point"), 1)?[0];
        Ok((scale, zero))
    }
}

/// The pieces that words are made of, each with how common it is, in the order of the file.
pub fn pieces(path: &Path) -> io::Result<Vec<(Vec<u8>, f32)>> {
    let mut file = Reader(BufReader::new(File::open(path)?));
    let end = file.0.get_ref().metadata()?.len();
    let mut pieces = Vec::new();
    while file.at()? < end {
        let model = file.field()?;
        if model.number != 1 {
            file.skip(&model)?;
            continue;
        }
        let end = file.at()? + model.value;
        let (mut piece, mut score) = (Vec::new(), 0.0);
        while file.at()? < end {
            let field = file.field()?;
            match (field.number, field.wire) {
                (1, 2) => piece = file.bytes(field.value)?,
                (2, 5) => score = f32::from_bits(field.value as u32),
                _ => file.skip(&field)?,
            }
        }
        pieces.push((piece, score));
    }
    Ok(pieces)
}
