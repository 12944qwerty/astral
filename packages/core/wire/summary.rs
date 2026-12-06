use std::fmt::Write;

const MAX_OPS: usize = 6000;
const MAX_DEPTH: usize = 6;
const MAX_ITEMS: u32 = 4096;
const TEXT_PROPERTIES: [u16; 3] = [499, 11, 354];

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
    failed: bool,
}

impl Reader<'_> {
    fn take(&mut self, count: usize) -> Option<&[u8]> {
        if self.failed || self.bytes.len() - self.offset < count {
            self.failed = true;
            return None;
        }
        let taken = &self.bytes[self.offset..self.offset + count];
        self.offset += count;
        Some(taken)
    }

    fn array<const N: usize>(&mut self) -> [u8; N] {
        self.take(N).map(|bytes| bytes.try_into().unwrap_or([0; N])).unwrap_or([0; N])
    }

    fn u8(&mut self) -> u8 {
        self.array::<1>()[0]
    }

    fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.array())
    }

    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.array())
    }

    fn i32(&mut self) -> i32 {
        i32::from_le_bytes(self.array())
    }

    fn u64(&mut self) -> u64 {
        u64::from_le_bytes(self.array())
    }

    fn count(&mut self) -> Option<u32> {
        let count = self.u32();
        if count > MAX_ITEMS {
            self.failed = true;
            return None;
        }
        Some(count)
    }
}

fn fnv1a(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .fold(2_166_136_261u32, |hash, byte| (hash ^ u32::from(*byte)).wrapping_mul(16_777_619))
}

fn identifier(bytes: &[u8]) -> bool {
    !bytes.is_empty()
        && bytes.len() <= 48
        && bytes
            .iter()
            .all(|character| character.is_ascii_alphanumeric() || b"_-.:%#".contains(character))
}

fn general(value: f64, precision: i32) -> String {
    if value == 0.0 {
        return "0".into();
    }
    if !value.is_finite() {
        return if value.is_nan() {
            "nan".into()
        } else if value > 0.0 {
            "inf".into()
        } else {
            "-inf".into()
        };
    }
    let exponent = value.abs().log10().floor() as i32;
    let rounded: f64 = format!("{:.*e}", (precision - 1) as usize, value).parse().unwrap_or(value);
    let exponent = if rounded.abs() >= 10f64.powi(exponent + 1) {
        exponent + 1
    } else {
        exponent
    };
    if exponent < -4 || exponent >= precision {
        let scientific = format!("{:.*e}", (precision - 1) as usize, value);
        let (mantissa, power) = scientific.split_once('e').unwrap_or((&scientific, "0"));
        let mantissa = trimmed(mantissa);
        let power: i32 = power.parse().unwrap_or(0);
        let sign = if power < 0 { '-' } else { '+' };
        return format!("{mantissa}e{sign}{:02}", power.abs());
    }
    let decimals = (precision - 1 - exponent).max(0) as usize;
    trimmed(&format!("{value:.decimals$}")).to_owned()
}

fn trimmed(number: &str) -> &str {
    if number.contains('.') {
        number.trim_end_matches('0').trim_end_matches('.')
    } else {
        number
    }
}

struct Summary<'a> {
    reader: Reader<'a>,
    line: String,
    keep_strings: bool,
}

impl Summary<'_> {
    fn text(&mut self, length: u32, keep_identifier: bool) {
        let Some(bytes) = self.reader.take(length as usize) else { return };
        if keep_identifier && identifier(bytes) {
            let _ = write!(self.line, "\"{}\"", String::from_utf8_lossy(bytes));
        } else {
            let _ = write!(self.line, "{{\"n\":{length},\"h\":\"{:08x}\"}}", fnv1a(bytes));
        }
    }

    fn tagged(&mut self, depth: usize) {
        let tag = self.reader.u8();
        let _ = write!(self.line, "[{tag},");
        self.value(tag, depth);
        self.line.push(']');
    }

    fn value(&mut self, tag: u8, depth: usize) {
        if depth > MAX_DEPTH {
            self.reader.failed = true;
            return;
        }
        match tag {
            0 => self.line.push_str("null"),
            1 => self.line.push_str("false"),
            2 => self.line.push_str("true"),
            3 => {
                let value = self.reader.i32();
                let _ = write!(self.line, "{value}");
            }
            4 => {
                let value = self.reader.u64() as i64;
                let _ = write!(self.line, "{value}");
            }
            5 => {
                let value = f64::from_bits(self.reader.u64());
                self.line.push_str(&general(value, 6));
            }
            6 => {
                let length = self.reader.u32();
                self.text(length, self.keep_strings);
            }
            7 => {
                let Some(count) = self.reader.count() else { return };
                self.line.push('[');
                for index in 0..count {
                    if self.reader.failed {
                        break;
                    }
                    if index > 0 {
                        self.line.push(',');
                    }
                    self.tagged(depth + 1);
                }
                self.line.push(']');
            }
            8 => {
                let Some(count) = self.reader.count() else { return };
                self.line.push_str("{\"m\":[");
                for index in 0..count {
                    if self.reader.failed {
                        break;
                    }
                    if index > 0 {
                        self.line.push(',');
                    }
                    let key = self.reader.u16();
                    let _ = write!(self.line, "[{key},");
                    self.tagged(depth + 1);
                    self.line.push(']');
                }
                self.line.push_str("]}");
            }
            9 => {
                let quad: Vec<String> = (0..4).map(|_| general(f64::from(f32::from_bits(self.reader.u32())), 4)).collect();
                let _ = write!(self.line, "[{}]", quad.join(","));
            }
            10 => {
                let Some(count) = self.reader.count() else { return };
                self.line.push_str("{\"k\":[");
                for index in 0..count {
                    if self.reader.failed {
                        break;
                    }
                    if index > 0 {
                        self.line.push(',');
                    }
                    self.line.push('[');
                    let length = self.reader.u32();
                    self.text(length, true);
                    self.line.push(',');
                    self.tagged(depth + 1);
                    self.line.push(']');
                }
                self.line.push_str("]}");
            }
            11 => {
                let Some(count) = self.reader.count() else { return };
                if self.reader.take(count as usize * 4).is_none() {
                    return;
                }
                let _ = write!(self.line, "{{\"words\":{count}}}");
            }
            12 => {
                let cached = self.reader.u32();
                let edits = self.reader.u16();
                if self.reader.take(usize::from(edits) * 6).is_none() {
                    return;
                }
                let _ = write!(self.line, "{{\"cached\":{cached},\"edits\":{edits}}}");
            }
            _ => self.reader.failed = true,
        }
    }

    fn properties(&mut self) {
        let count = self.reader.u16();
        self.line.push('[');
        for index in 0..count {
            if self.reader.failed {
                break;
            }
            if index > 0 {
                self.line.push(',');
            }
            let property = self.reader.u16();
            let tag = self.reader.u8();
            let _ = write!(self.line, "[{property},{tag},");
            self.keep_strings = !TEXT_PROPERTIES.contains(&property);
            self.value(tag, 0);
            self.keep_strings = false;
            self.line.push(']');
        }
        self.line.push(']');
    }

    fn ids(&mut self) {
        let Some(count) = self.reader.count() else { return };
        self.line.push('[');
        for index in 0..count {
            if self.reader.failed {
                break;
            }
            if index > 0 {
                self.line.push(',');
            }
            let id = self.reader.i32();
            let _ = write!(self.line, "{id}");
        }
        self.line.push(']');
    }

    fn op(&mut self, op: u8) {
        match op {
            1 => {
                let view = self.reader.i32();
                let length = self.reader.u16();
                let _ = write!(self.line, ",{view},");
                self.text(u32::from(length), true);
                self.line.push(',');
                self.properties();
            }
            2 => {
                let view = self.reader.i32();
                let _ = write!(self.line, ",{view},");
                self.properties();
            }
            3 => {
                let parent = self.reader.i32();
                let _ = write!(self.line, ",{parent},");
                self.ids();
            }
            4 | 9 => {
                self.line.push(',');
                self.ids();
            }
            5 => {
                let view = self.reader.i32();
                let _ = write!(self.line, ",{view}");
            }
            6 => {
                if self.reader.u8() != 0 {
                    let view = self.reader.i32();
                    let _ = write!(self.line, ",{view}");
                }
            }
            7 => {
                let view = self.reader.i32();
                let tag = self.reader.u8();
                let _ = write!(self.line, ",{view},[{tag},");
                self.value(tag, 0);
                self.line.push(']');
            }
            8 => {}
            10 => {
                let parent = self.reader.i32();
                let _ = write!(self.line, ",{parent},[");
                let Some(edits) = self.reader.count() else { return };
                for index in 0..edits {
                    if self.reader.failed {
                        break;
                    }
                    let keep = self.reader.u32();
                    let drop = self.reader.u32();
                    let _ = write!(self.line, "{}[{keep},{drop},", if index > 0 { "," } else { "" });
                    self.ids();
                    self.line.push(']');
                }
                self.line.push(']');
            }
            _ => self.reader.failed = true,
        }
    }
}

pub fn summarise(bytes: &[u8]) -> (i32, String) {
    let mut summary = Summary {
        reader: Reader {
            bytes,
            offset: 0,
            failed: false,
        },
        line: String::new(),
        keep_strings: false,
    };
    let version = summary.reader.u8();
    let _ = write!(summary.line, "{{\"v\":{version},\"bytes\":{},\"ops\":[", bytes.len());
    let mut count = 0;
    if version == 1 {
        while !summary.reader.failed && summary.reader.offset < bytes.len() && count < MAX_OPS {
            let op = summary.reader.u8();
            let _ = write!(summary.line, "{}[{op}", if count > 0 { "," } else { "" });
            summary.op(op);
            summary.line.push(']');
            count += 1;
        }
    }
    let complete = !summary.reader.failed && summary.reader.offset == bytes.len();
    let _ = write!(summary.line, "],\"complete\":{complete},\"overflow\":false}}");
    let result = if summary.reader.failed {
        -1
    } else {
        i32::try_from(count).unwrap_or(i32::MAX)
    };
    (result, summary.line)
}
