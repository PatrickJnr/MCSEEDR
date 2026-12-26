use std::borrow::Cow;
use std::io::Read;

const DEEPEST: usize = 512;
const MOST_VALUES: usize = 50_000;
const LONGEST_INTS: usize = 16;
const GZIP: [u8; 2] = [0x1f, 0x8b];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Java,
    Bedrock,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Tag {
    Whole(i64),
    Real(f64),
    Text(String),
    Ints(Vec<i32>),
    List(Vec<Tag>),
    Map(Vec<(String, Tag)>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Fault {
    #[error("it ends in the middle")]
    Short,
    #[error("its compressed data is damaged")]
    Packed,
    #[error("it unpacks to more than {0} MB")]
    Swollen(u64),
    #[error("it is nested too deeply")]
    Deep,
    #[error("it holds too many entries")]
    Many,
    #[error("it states an impossible length")]
    Length,
    #[error("it holds the unknown data type {0}")]
    Kind(u8),
    #[error("a text in it is not readable")]
    Text,
    #[error("it holds no world")]
    Foreign,
}

pub type Keep = fn(&str, &str) -> bool;

impl Tag {
    pub fn get(&self, name: &str) -> Option<&Tag> {
        let Tag::Map(entries) = self else {
            return None;
        };
        let mut entries = entries.iter().rev();
        entries.find_map(|(key, value)| (key == name).then_some(value))
    }

    pub fn at(&self, path: &[&str]) -> Option<&Tag> {
        path.iter().try_fold(self, |tag, name| tag.get(name))
    }

    pub fn whole(&self) -> Option<i64> {
        match self {
            Tag::Whole(value) => Some(*value),
            _ => None,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Tag::Text(text) => Some(text),
            _ => None,
        }
    }

    pub fn items(&self) -> &[Tag] {
        match self {
            Tag::List(items) => items,
            _ => &[],
        }
    }

    pub fn entries(&self) -> &[(String, Tag)] {
        match self {
            Tag::Map(entries) => entries,
            _ => &[],
        }
    }
}

pub fn unpack(bytes: &[u8], most: u64) -> Result<Cow<'_, [u8]>, Fault> {
    if !bytes.starts_with(&GZIP) {
        return Ok(Cow::Borrowed(bytes));
    }
    let mut plain = Vec::new();
    let mut source = flate2::read::GzDecoder::new(bytes).take(most + 1);
    source.read_to_end(&mut plain).map_err(|_| Fault::Packed)?;
    if plain.len() as u64 > most {
        return Err(Fault::Swollen(most >> 20));
    }
    Ok(Cow::Owned(plain))
}

pub fn read(bytes: &[u8], order: Order, keep: Keep) -> Result<Tag, Fault> {
    let mut reader = Reader {
        rest: bytes,
        order,
        left: MOST_VALUES,
        keep,
    };
    let kind = reader.byte()?;
    if kind != 10 {
        return Err(Fault::Kind(kind));
    }
    reader.label()?;
    reader.value(kind, "", 0)
}

struct Reader<'a> {
    rest: &'a [u8],
    order: Order,
    left: usize,
    keep: Keep,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], Fault> {
        let (taken, rest) = self.rest.split_at_checked(count).ok_or(Fault::Short)?;
        self.rest = rest;
        Ok(taken)
    }

    fn fixed<const N: usize>(&mut self) -> Result<[u8; N], Fault> {
        let mut bytes = [0; N];
        bytes.copy_from_slice(self.take(N)?);
        if self.order == Order::Bedrock {
            bytes.reverse();
        }
        Ok(bytes)
    }

    fn byte(&mut self) -> Result<u8, Fault> {
        Ok(self.take(1)?[0])
    }

    fn length(&mut self) -> Result<usize, Fault> {
        usize::try_from(i32::from_be_bytes(self.fixed()?)).map_err(|_| Fault::Length)
    }

    fn label(&mut self) -> Result<&'a [u8], Fault> {
        let length = u16::from_be_bytes(self.fixed()?);
        self.take(length as usize)
    }

    fn list(&mut self) -> Result<(u8, usize), Fault> {
        let kind = self.byte()?;
        let count = self.length()?;
        if kind == 0 && count > 0 {
            return Err(Fault::Kind(kind));
        }
        Ok((kind, count))
    }

    fn skip(&mut self, kind: u8, depth: usize) -> Result<(), Fault> {
        if depth > DEEPEST {
            return Err(Fault::Deep);
        }
        let size = match kind {
            7 => self.length()?,
            8 => return self.label().map(drop),
            9 => {
                let (kind, count) = self.list()?;
                let Some(size) = width(kind) else {
                    for _ in 0..count {
                        self.skip(kind, depth + 1)?;
                    }
                    return Ok(());
                };
                count.checked_mul(size).ok_or(Fault::Length)?
            }
            10 => loop {
                let kind = self.byte()?;
                if kind == 0 {
                    return Ok(());
                }
                self.label()?;
                self.skip(kind, depth + 1)?;
            },
            11 => self.length()?.checked_mul(4).ok_or(Fault::Length)?,
            12 => self.length()?.checked_mul(8).ok_or(Fault::Length)?,
            _ => width(kind).ok_or(Fault::Kind(kind))?,
        };
        self.take(size).map(drop)
    }

    fn value(&mut self, kind: u8, name: &str, depth: usize) -> Result<Tag, Fault> {
        if depth > DEEPEST {
            return Err(Fault::Deep);
        }
        self.left = self.left.checked_sub(1).ok_or(Fault::Many)?;
        Ok(match kind {
            1 => Tag::Whole(i8::from_be_bytes(self.fixed()?).into()),
            2 => Tag::Whole(i16::from_be_bytes(self.fixed()?).into()),
            3 => Tag::Whole(i32::from_be_bytes(self.fixed()?).into()),
            4 => Tag::Whole(i64::from_be_bytes(self.fixed()?)),
            5 => Tag::Real(f32::from_be_bytes(self.fixed()?).into()),
            6 => Tag::Real(f64::from_be_bytes(self.fixed()?)),
            8 => Tag::Text(text(self.label()?)?),
            9 => {
                let (kind, count) = self.list()?;
                let mut items = Vec::new();
                for _ in 0..count {
                    items.push(self.value(kind, name, depth + 1)?);
                }
                Tag::List(items)
            }
            10 => {
                let mut entries = Vec::new();
                loop {
                    let kind = self.byte()?;
                    if kind == 0 {
                        break;
                    }
                    let label = std::str::from_utf8(self.label()?).unwrap_or_default();
                    if (self.keep)(name, label) {
                        let value = self.value(kind, label, depth + 1)?;
                        entries.push((label.to_owned(), value));
                    } else {
                        self.skip(kind, depth + 1)?;
                    }
                }
                Tag::Map(entries)
            }
            11 => {
                let count = self.length()?;
                let bytes = self.take(count.checked_mul(4).ok_or(Fault::Length)?)?;
                let ints = bytes.as_chunks::<4>().0.iter().take(LONGEST_INTS);
                Tag::Ints(
                    ints.map(|int| match self.order {
                        Order::Java => i32::from_be_bytes(*int),
                        Order::Bedrock => i32::from_le_bytes(*int),
                    })
                    .collect(),
                )
            }
            _ => {
                self.skip(kind, depth)?;
                Tag::List(Vec::new())
            }
        })
    }
}

fn width(kind: u8) -> Option<usize> {
    match kind {
        0 => Some(0),
        1 => Some(1),
        2 => Some(2),
        3 | 5 => Some(4),
        4 | 6 => Some(8),
        _ => None,
    }
}

fn text(bytes: &[u8]) -> Result<String, Fault> {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok(text.to_owned());
    }
    let mut units = Vec::with_capacity(bytes.len());
    let mut rest = bytes.iter().map(|byte| u16::from(*byte));
    let follow = |rest: &mut dyn Iterator<Item = u16>| match rest.next() {
        Some(byte) if byte & 0xc0 == 0x80 => Ok(byte & 0x3f),
        _ => Err(Fault::Text),
    };
    while let Some(first) = rest.next() {
        units.push(match first {
            0x00..=0x7f => first,
            0xc0..=0xdf => (first & 0x1f) << 6 | follow(&mut rest)?,
            0xe0..=0xef => {
                let high = (first & 0x0f) << 12 | follow(&mut rest)? << 6;
                high | follow(&mut rest)?
            }
            _ => return Err(Fault::Text),
        });
    }
    Ok(String::from_utf16_lossy(&units))
}
