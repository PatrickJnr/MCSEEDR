use crate::textures::BlockTextures;
use crate::zoo::DYES;
use chunker_nbt::{Compound, List, Tag};
use mcseedr_core::{ActorClip, ActorFace, ActorFinish, ActorLayer, ActorMesh};
use rustc_hash::FxHashMap;
use serde_json::Value;
use std::sync::Arc;

const LAST_JSON_TEXT: i64 = 4189;
const MOST_CHARACTERS: usize = 400;
const NO_SPACE: char = '\u{200c}';
const PAINTS: [u32; 16] = [
    0xffffff, 0xff681f, 0xff00ff, 0x9ac0cd, 0xffff00, 0xbfff00, 0xff69b4, 0x808080, 0xd3d3d3,
    0x00ffff, 0xa020f0, 0x0000ff, 0x8b4513, 0x00ff00, 0xff0000, 0x000000,
];
const BLACK_GLOW: u32 = 0xf0ebcc;
const INKS: [(&str, u32); 16] = [
    ("black", 0x000000),
    ("dark_blue", 0x0000aa),
    ("dark_green", 0x00aa00),
    ("dark_aqua", 0x00aaaa),
    ("dark_red", 0xaa0000),
    ("dark_purple", 0xaa00aa),
    ("gold", 0xffaa00),
    ("gray", 0xaaaaaa),
    ("dark_gray", 0x555555),
    ("blue", 0x5555ff),
    ("green", 0x55ff55),
    ("aqua", 0x55ffff),
    ("red", 0xff5555),
    ("light_purple", 0xff55ff),
    ("yellow", 0xffff55),
    ("white", 0xffffff),
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Style {
    ink: Option<u32>,
    bold: bool,
    italic: bool,
    underlined: bool,
    struck: bool,
}

impl Style {
    fn of(self, tag: &Compound) -> Self {
        let flag = |key: &str, usual: bool| tag.get_bool(key).unwrap_or(usual);
        Self {
            ink: tag.get_str("color").and_then(ink).or(self.ink),
            bold: flag("bold", self.bold),
            italic: flag("italic", self.italic),
            underlined: flag("underlined", self.underlined),
            struck: flag("strikethrough", self.struck),
        }
    }

    fn codes(self) -> String {
        let mut codes = "§r".to_string();
        if let Some(ink) = self.ink {
            codes += &format!("§#{ink:06x}");
        }
        let marks = [
            (self.bold, "§l"),
            (self.italic, "§o"),
            (self.underlined, "§n"),
            (self.struck, "§m"),
        ];
        codes.extend(marks.iter().filter(|(on, _)| *on).map(|(_, code)| *code));
        codes
    }
}

fn ink(name: &str) -> Option<u32> {
    match name.strip_prefix('#') {
        Some(digits) => u32::from_str_radix(digits, 16)
            .ok()
            .filter(|ink| *ink <= 0xffffff),
        None => INKS
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, ink)| *ink),
    }
}

fn write(tag: &Tag, style: Style, out: &mut String) {
    match tag {
        Tag::String(text) => {
            let text = text.replace('\n', " ");
            if !text.is_empty() {
                *out += &format!("{}{text}", style.codes());
            }
        }
        Tag::List(parts) => {
            let first = parts.get(0).and_then(Tag::as_compound);
            let style = first.map_or(style, |first| style.of(first));
            parts.iter().for_each(|part| write(part, style, out));
        }
        Tag::Compound(tag) => {
            let style = style.of(tag);
            let own = ["", "text"].into_iter().filter_map(|key| tag.get(key));
            let extra = tag.get_list("extra").into_iter().flat_map(List::iter);
            own.chain(extra).for_each(|part| write(part, style, out));
        }
        _ => {}
    }
}

fn component(json: &Value) -> Compound {
    let all = |parts: &[Value]| parts.iter().map(component).collect::<List>();
    let mut tag = Compound::new();
    match json {
        Value::Array(parts) => {
            tag.insert("", all(parts));
        }
        Value::Object(fields) => {
            for (key, value) in fields {
                match value {
                    Value::Array(parts) => tag.insert(key.as_str(), all(parts)),
                    Value::String(text) => tag.insert(key.as_str(), text.as_str()),
                    Value::Bool(on) => tag.insert(key.as_str(), *on),
                    _ => continue,
                };
            }
        }
        Value::String(text) => {
            tag.insert("text", text.as_str());
        }
        other => {
            tag.insert("text", other.to_string());
        }
    }
    tag
}

fn line(tag: &Tag) -> String {
    let json = tag
        .as_str()
        .filter(|text| text.starts_with(['"', '{', '[']))
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .map(|json| Tag::Compound(component(&json)));
    let mut out = String::new();
    write(json.as_ref().unwrap_or(tag), Style::default(), &mut out);
    out.chars().take(MOST_CHARACTERS).collect()
}

pub(crate) fn spell_out(tag: &mut Compound, data_version: i64) {
    if data_version <= LAST_JSON_TEXT {
        return;
    }
    for side in ["front_text", "back_text"] {
        let side = tag.get_mut(side).and_then(Tag::as_compound_mut);
        let Some(side) = side else {
            continue;
        };
        let Some(lines) = side.get_list("messages") else {
            continue;
        };
        let lines: List = lines
            .iter()
            .map(|line| {
                let mut whole = Compound::new();
                whole.insert("text", line.clone());
                whole
            })
            .collect();
        side.insert("messages", lines);
    }
}

pub(crate) fn sign_look(block: &str, tag: &Compound) -> Option<String> {
    let block = block.strip_prefix("minecraft:").unwrap_or(block);
    let shape = ["wall_hanging_sign", "hanging_sign", "wall_sign", "sign"]
        .into_iter()
        .find(|shape| block.ends_with(shape))?;
    let side = |tag: &Compound, lines: Vec<String>, [color, glow]: [&str; 2]| {
        let color = tag.get_str(color).unwrap_or("black");
        let glow = tag.get_bool(glow).unwrap_or(false);
        let lines = lines.join("\n");
        format!("\n{color}\n{glow}\n{lines}")
    };
    let sides = ["front_text", "back_text"].map(|name| {
        let text = tag.get_compound(name)?;
        let mut lines: Vec<String> = text.get_list("messages")?.iter().map(line).collect();
        lines.resize(4, String::new());
        let blank = lines.iter().all(String::is_empty);
        (!blank).then(|| side(text, lines, ["color", "has_glowing_text"]))
    });
    let old = || {
        let lines = ["Text1", "Text2", "Text3", "Text4"];
        let lines = lines.map(|name| tag.get(name).map(line).unwrap_or_default());
        let blank = lines.iter().all(String::is_empty);
        (!blank).then(|| side(tag, lines.to_vec(), ["Color", "GlowingText"]))
    };
    let [front, back] = sides;
    let front = front.or_else(old);
    if front.is_none() && back.is_none() {
        return None;
    }
    let empty = || "\nblack\nfalse\n\n\n\n".to_string();
    let [front, back] = [front, back].map(|side| side.unwrap_or_else(empty));
    Some(format!("{shape}{front}{back}"))
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Glyph {
    pub at: [f32; 4],
    pub size: [f32; 2],
    pub top: f32,
    pub advance: f32,
}

#[derive(Debug, Default)]
pub(crate) struct Letters(pub FxHashMap<char, Glyph>);

impl Letters {
    fn advance(&self, letter: char, style: Style) -> f32 {
        let wide = self.0.get(&letter).map_or(6.0, |glyph| glyph.advance);
        wide + if style.bold && wide > 0.0 { 1.0 } else { 0.0 }
    }

    fn fitted(&self, line: &str, room: f32) -> Vec<(char, Style)> {
        let mut style = Style::default();
        let mut letters: Vec<(char, Style)> = Vec::new();
        let mut wide = 0.0;
        let mut rest = line.chars();
        while let Some(letter) = rest.next() {
            if letter == '§' {
                let Some(code) = rest.next() else {
                    break;
                };
                match code.to_ascii_lowercase() {
                    '#' => {
                        let digits: String = rest.by_ref().take(6).collect();
                        style.ink = ink(&format!("#{digits}"));
                    }
                    'l' => style.bold = true,
                    'o' => style.italic = true,
                    'n' => style.underlined = true,
                    'm' => style.struck = true,
                    'r' => style = Style::default(),
                    code => {
                        if let Some(index) = code.to_digit(16) {
                            style = Style {
                                ink: Some(INKS[index as usize].1),
                                ..Style::default()
                            };
                        }
                    }
                }
                continue;
            }
            wide += self.advance(letter, style);
            if wide > room {
                let last = letters.iter().rposition(|(letter, _)| *letter == ' ');
                if letter != ' ' {
                    letters.truncate(last.unwrap_or(letters.len()));
                }
                break;
            }
            letters.push((letter, style));
        }
        letters
    }
}

struct Board {
    base: [f32; 3],
    lift: [f32; 2],
    scale: f32,
    line: f32,
    room: f32,
    back: bool,
}

impl Board {
    fn of(shape: &str, back: bool) -> Option<Self> {
        let hanging = Self {
            base: [0.0, 0.625, 0.0],
            lift: [-0.32, 0.073],
            scale: 0.0140625,
            line: 9.0,
            room: 60.0,
            back,
        };
        let sign = Self {
            base: [0.0, 0.5, 0.0],
            lift: [1.0 / 3.0, 0.046_666_667],
            scale: 0.010_416_667,
            line: 10.0,
            room: 90.0,
            back,
        };
        match shape {
            "sign" => Some(sign),
            "wall_sign" => Some(Self {
                base: [0.0, 0.1875, -0.4375],
                ..sign
            }),
            "hanging_sign" | "wall_hanging_sign" => Some(hanging),
            _ => None,
        }
    }

    fn face(
        &self,
        [left, top, right, bottom]: [f32; 4],
        lean: [f32; 2],
        uv: [f32; 4],
    ) -> ActorFace {
        let side = if self.back { -1.0 } else { 1.0 };
        let corners = [
            (left + lean[0], top),
            (left + lean[1], bottom),
            (right + lean[1], bottom),
            (right + lean[0], top),
        ];
        let [u1, v1, u2, v2] = uv;
        ActorFace {
            part: 0,
            corners: corners.map(|(x, y)| {
                [
                    self.base[0] + x * self.scale * side,
                    self.base[1] + self.lift[0] - y * self.scale,
                    self.base[2] + self.lift[1] * side,
                ]
            }),
            uv: [[u1, v1], [u1, v2], [u2, v2], [u2, v1]],
        }
    }
}

fn scaled(ink: u32, by: f32) -> u32 {
    let part = |shift: u32| ((ink >> shift & 255) as f32 * by) as u32;
    part(16) << 16 | part(8) << 8 | part(0)
}

pub(crate) fn sign_words(look: &str, textures: &BlockTextures) -> Option<ActorClip> {
    let mut words = look.split('\n');
    let shape = words.next()?;
    let fronts = [Board::of(shape, false)?, Board::of(shape, true)?];
    let letters = &textures.letters;
    let [side, tall] = [textures.atlas.width, textures.atlas.height].map(|side| side as f32);
    let [x, y, w, h] = textures.sheet("white")?.map(|part| part as f32);
    let solid = [
        (x + w * 0.25) / side,
        (y + h * 0.25) / tall,
        (x + w * 0.75) / side,
        (y + h * 0.75) / tall,
    ];
    let mut groups: Vec<((bool, u32, bool), Vec<ActorFace>)> = Vec::new();
    for board in fronts {
        let paint = words.next()?;
        let paint = DYES.iter().position(|dye| *dye == paint);
        let paint = PAINTS[paint.unwrap_or(PAINTS.len() - 1)];
        let glows = words.next()? == "true";
        let dark = if paint == 0 && glows {
            BLACK_GLOW
        } else {
            scaled(paint, 0.4)
        };
        for row in 0..4 {
            let line = letters.fitted(words.next()?, board.room);
            let wide = line
                .iter()
                .map(|(letter, style)| letters.advance(*letter, *style));
            let wide = wide.sum::<f32>().ceil();
            let mut pen = -(wide / 2.0).floor();
            let top = (row as f32 - 2.0) * board.line;
            for (letter, style) in line {
                let step = letters.advance(letter, style);
                let mut put = |ink: u32, outline: bool, shift: [f32; 2]| {
                    let key = (!outline, ink, glows);
                    let faces = match groups.iter_mut().position(|(known, _)| *known == key) {
                        Some(at) => &mut groups[at].1,
                        None => {
                            groups.push((key, Vec::new()));
                            &mut groups.last_mut().expect("a group was just added").1
                        }
                    };
                    let (pen, top) = (pen + shift[0], top + shift[1]);
                    let mut bar = |low: [f32; 2], high: [f32; 2]| {
                        let place = [pen + low[0], top + low[1], pen + high[0], top + high[1]];
                        faces.push(board.face(place, [0.0; 2], solid));
                    };
                    if style.underlined {
                        bar([-1.0, 8.0], [step, 9.0]);
                    }
                    if style.struck {
                        bar([-1.0, 3.5], [step, 4.5]);
                    }
                    let Some(glyph) = letters.0.get(&letter) else {
                        bar([0.0, 0.0], [5.0, 1.0]);
                        bar([0.0, 7.0], [5.0, 8.0]);
                        bar([0.0, 1.0], [1.0, 7.0]);
                        bar([4.0, 1.0], [5.0, 7.0]);
                        return;
                    };
                    if glyph.size[0] <= 0.0 {
                        return;
                    }
                    let (high, low) = (glyph.top, glyph.top + glyph.size[1]);
                    let lean = if style.italic {
                        [high, low].map(|edge| 1.0 - 0.25 * edge)
                    } else {
                        [0.0; 2]
                    };
                    for again in 0..=usize::from(style.bold) {
                        let left = pen + again as f32;
                        let place = [left, top + high, left + glyph.size[0], top + low];
                        faces.push(board.face(place, lean, glyph.at));
                    }
                };
                if glows {
                    for around in (0..9).filter(|around| *around != 4) {
                        put(
                            dark,
                            true,
                            [(around % 3 - 1) as f32, (around / 3 - 1) as f32],
                        );
                    }
                }
                let own = if glows { paint } else { dark };
                put(style.ink.unwrap_or(own), false, [0.0; 2]);
                pen += step;
            }
        }
    }
    groups.sort_by_key(|(key, _)| key.0);
    let still = [[
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ]];
    let layers = groups.into_iter().filter(|(_, faces)| !faces.is_empty());
    let layers: Vec<ActorLayer> = layers
        .map(|((_, ink, bright), faces)| ActorLayer {
            mesh: Arc::new(ActorMesh { parts: 1, faces }),
            bones: still.into(),
            sheet: [0, 0, textures.atlas.width, textures.atlas.height],
            finish: ActorFinish::Blend,
            tints: vec![[(ink >> 16) as u8, (ink >> 8) as u8, ink as u8, 255]],
            bright,
            flat: true,
            scroll: [0.0; 2],
        })
        .collect();
    (!layers.is_empty()).then(|| ActorClip::new(layers, 1, 1.0))
}

pub(crate) struct LetterSet {
    pub file: String,
    height: f32,
    ascent: f32,
    rows: Vec<Vec<char>>,
}

pub(crate) fn letter_sets(read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Vec<LetterSet> {
    fn collect(
        name: &str,
        deep: usize,
        read: &dyn Fn(&str) -> Option<Vec<u8>>,
        sets: &mut Vec<LetterSet>,
    ) -> Option<()> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        let json: Value = serde_json::from_slice(&read(&format!("font/{name}.json"))?).ok()?;
        for provider in json.get("providers")?.as_array()? {
            let text = |key: &str| provider.get(key).and_then(Value::as_str);
            let number = |key: &str| provider.get(key).and_then(Value::as_f64);
            match text("type") {
                Some("reference") if deep > 0 => {
                    text("id").and_then(|name| collect(name, deep - 1, read, sets));
                }
                Some("bitmap") => {
                    let (Some(file), Some(rows)) = (
                        text("file"),
                        provider.get("chars").and_then(Value::as_array),
                    ) else {
                        continue;
                    };
                    let file = file.strip_prefix("minecraft:").unwrap_or(file);
                    let rows = rows.iter().filter_map(Value::as_str);
                    sets.push(LetterSet {
                        file: format!("textures/{file}"),
                        height: number("height").unwrap_or(8.0) as f32,
                        ascent: number("ascent").unwrap_or(7.0) as f32,
                        rows: rows.map(|row| row.chars().collect()).collect(),
                    });
                }
                _ => {}
            }
        }
        Some(())
    }
    let mut sets = Vec::new();
    collect("default", 4, read, &mut sets);
    sets
}

pub(crate) fn letters(
    sets: &[LetterSet],
    side: u32,
    sheet: impl Fn(&str) -> Option<[u32; 4]>,
    filled: impl Fn(u32, u32) -> bool,
) -> Letters {
    let blank = |advance| Glyph {
        at: [0.0; 4],
        size: [0.0; 2],
        top: 0.0,
        advance,
    };
    let mut known = FxHashMap::default();
    known.insert(' ', blank(4.0));
    known.insert(NO_SPACE, blank(0.0));
    for set in sets {
        let across = set.rows.iter().map(Vec::len).max().unwrap_or(0) as u32;
        let down = set.rows.len() as u32;
        let Some([x, y, w, h]) = sheet(&set.file) else {
            continue;
        };
        if across == 0 || down == 0 || w < across || h < down {
            continue;
        }
        let (cell_w, cell_h) = (w / across, h / down);
        let scale = set.height / cell_h as f32;
        for (row, line) in set.rows.iter().enumerate() {
            for (column, letter) in line.iter().enumerate() {
                if *letter == '\0' || known.contains_key(letter) {
                    continue;
                }
                let (left, top) = (x + column as u32 * cell_w, y + row as u32 * cell_h);
                let inked = |column: &u32| (0..cell_h).any(|row| filled(left + column, top + row));
                let wide = (0..cell_w).rev().find(inked).map_or(0, |last| last + 1);
                let edges = [left, top, left + wide, top + cell_h];
                known.insert(
                    *letter,
                    Glyph {
                        at: edges.map(|edge| edge as f32 / side as f32),
                        size: [wide as f32 * scale, set.height],
                        top: 7.0 - set.ascent,
                        advance: (0.5 + wide as f32 * scale).floor() + 1.0,
                    },
                );
            }
        }
    }
    Letters(known)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zoo::Motion;
    use std::path::Path;

    fn sign(lines: impl IntoIterator<Item = &'static str>) -> Compound {
        let mut text = Compound::new();
        text.insert("messages", lines.into_iter().collect::<List>());
        text.insert("color", "red");
        text.insert("has_glowing_text", true);
        let mut sign = Compound::new();
        sign.insert("front_text", text);
        sign
    }

    #[test]
    fn signs_of_every_format_read_the_same() {
        let look = |tag: &Compound| sign_look("minecraft:oak_wall_sign", tag);
        let words = "wall_sign\nred\ntrue\n§rHome\n\n\n\nblack\nfalse\n\n\n\n";
        let json = sign([r#""Home""#, r#"{"text":""}"#, "", r#""""#]);
        assert_eq!(look(&json).as_deref(), Some(words));

        let mut plain = sign(["Home", "", "", ""]);
        spell_out(&mut plain, LAST_JSON_TEXT + 1);
        assert_eq!(look(&plain).as_deref(), Some(words));

        let mut old = Compound::new();
        old.insert("Text1", r#"{"text":"Home"}"#);
        old.insert("Color", "red");
        old.insert("GlowingText", true);
        assert_eq!(look(&old).as_deref(), Some(words));

        assert_eq!(look(&sign([r#""""#; 4])), None);
        assert_eq!(sign_look("minecraft:chest", &json), None);
    }

    #[test]
    fn plain_text_that_looks_like_json_stays_as_written() {
        let mut quoted = sign([r#""hi""#, "[1]", "", ""]);
        spell_out(&mut quoted, LAST_JSON_TEXT + 1);
        let look = sign_look("minecraft:oak_sign", &quoted).unwrap();
        assert!(look.contains("\n§r\"hi\"\n§r[1]\n"), "{look}");
    }

    #[test]
    fn lines_keep_their_styles_and_end_at_the_edge() {
        let styled = r##"{"text":"a","bold":true,"extra":[{"text":"b","color":"#0a0b0c"},"c"]}"##;
        assert_eq!(line(&Tag::from(styled)), "§r§la§r§#0a0b0c§lb§r§lc");
        let letters = Letters::default();
        let shown = |text: &str| -> String {
            let fitted = letters.fitted(text, 30.0);
            fitted.iter().map(|(letter, _)| *letter).collect()
        };
        assert_eq!(shown("ab cdefg"), "ab");
        assert_eq!(shown("abcdefg"), "abcde");
        assert_eq!(shown("§labcdefg"), "abcd");
        assert_eq!(shown("ends§"), "ends");
        let [(_, red)] = letters.fitted("§l§cx", 30.0)[..] else {
            panic!("one letter");
        };
        assert_eq!((red.ink, red.bold), (Some(0xff5555), false));
    }

    #[test]
    fn installed_jars_write_on_their_signs() {
        let base = std::env::var_os("LOCALAPPDATA").unwrap_or_default();
        let jars = Path::new(&base).join("MCSEEDR/jars");
        for version in ["1.18", "1.21.1", "26.3"] {
            let Some(textures) = BlockTextures::load_from_jars_dir(&jars, version) else {
                continue;
            };
            let [_, _, wide, high] = textures
                .sheet("textures/entity/creeper/creeper.png")
                .unwrap();
            assert_eq!([wide, high], [64, 32], "{version}");
            for (letter, advance) in [('i', 2.0), ('A', 6.0), ('é', 6.0), (' ', 4.0)] {
                let glyph = textures.letters.0.get(&letter).unwrap();
                assert_eq!(glyph.advance, advance, "{version} {letter}");
            }
            let look = sign_look("minecraft:oak_wall_sign", &sign([r#""Home""#; 4])).unwrap();
            let clip = textures.mob_clip(&look, Motion::Still).unwrap();
            let [outline, words] = &clip.layers[..] else {
                panic!("{version} {}", clip.layers.len());
            };
            assert_eq!(words.mesh.faces.len(), 16, "{version}");
            assert_eq!(outline.mesh.faces.len(), 128, "{version}");
            assert_eq!(words.tints, [[255, 0, 0, 255]], "{version}");
            assert!(words.bright && clip.low[0] > -0.5 && clip.high[0] < 0.5);
        }
    }
}
