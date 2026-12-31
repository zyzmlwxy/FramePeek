//! Bounded, borrowing decoder for wire control packets. The (much larger)
//! verified torrent dictionary is parsed separately by the UI.
use anyhow::{bail, ensure, Context, Result};

#[derive(Debug)]
pub(crate) enum Value<'a> {
    Bytes(&'a [u8]),
    Int(i64),
    List(Vec<Value<'a>>),
    Dict(Vec<(&'a [u8], Value<'a>)>),
}

impl<'a> Value<'a> {
    pub fn get(&self, key: &[u8]) -> Option<&Value<'a>> {
        if let Self::Dict(items) = self {
            items.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
        } else {
            None
        }
    }
    pub fn int(&self) -> Option<i64> {
        if let Self::Int(n) = self {
            Some(*n)
        } else {
            None
        }
    }
    pub fn bytes(&self) -> Option<&'a [u8]> {
        if let Self::Bytes(b) = self {
            Some(b)
        } else {
            None
        }
    }
    pub fn list(&self) -> Option<&[Value<'a>]> {
        if let Self::List(items) = self {
            Some(items)
        } else {
            None
        }
    }
}

pub(crate) fn parse(packet: &[u8]) -> Result<Value<'_>> {
    let (value, rest) = prefix(packet)?;
    ensure!(rest.is_empty(), "trailing bencode");
    Ok(value)
}

// BEP 9 data messages have a dictionary immediately followed by raw bytes.
pub(crate) fn prefix(packet: &[u8]) -> Result<(Value<'_>, &[u8])> {
    ensure!(packet.len() <= 256 * 1024, "oversize control packet");
    let mut decoder = Decoder {
        input: packet,
        budget: 8192,
    };
    let value = decoder.value(0)?;
    Ok((value, decoder.input))
}

struct Decoder<'a> {
    input: &'a [u8],
    budget: usize,
}

impl<'a> Decoder<'a> {
    fn number(&mut self, stop: u8) -> Result<&'a str> {
        let end = self
            .input
            .iter()
            .take(21)
            .position(|b| *b == stop)
            .context("missing delimiter")?;
        let raw = std::str::from_utf8(&self.input[..end])?;
        ensure!(
            !raw.starts_with('+')
                && !raw.starts_with("-0")
                && (raw.len() == 1 || !raw.starts_with('0')),
            "invalid number"
        );
        self.input = &self.input[end + 1..];
        Ok(raw)
    }

    fn string(&mut self) -> Result<&'a [u8]> {
        let n: usize = self.number(b':')?.parse()?;
        let (s, tail) = self.input.split_at_checked(n).context("short string")?;
        self.input = tail;
        Ok(s)
    }

    fn value(&mut self, depth: u8) -> Result<Value<'a>> {
        ensure!(
            depth <= 16 && self.budget > 0,
            "excessive nesting or item count"
        );
        self.budget -= 1;
        let (&tag, rest) = self.input.split_first().context("missing value")?;
        if tag.is_ascii_digit() {
            return Ok(Value::Bytes(self.string()?));
        }
        self.input = rest;
        match tag {
            b'i' => Ok(Value::Int(self.number(b'e')?.parse()?)),
            b'd' => {
                let mut pairs = Vec::new();
                while self.input.first() != Some(&b'e') {
                    pairs.push((self.string()?, self.value(depth + 1)?));
                }
                self.input = &self.input[1..];
                Ok(Value::Dict(pairs))
            }
            b'l' => {
                let mut items = Vec::new();
                while self.input.first() != Some(&b'e') {
                    items.push(self.value(depth + 1)?);
                }
                self.input = &self.input[1..];
                Ok(Value::List(items))
            }
            _ => bail!("invalid bencode"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn binary_and_bounds() {
        let (header, rest) = prefix(b"d4:sizei22ee\x00\xff").unwrap();
        assert_eq!(header.get(b"size").unwrap().int(), Some(22));
        assert_eq!(rest, b"\x00\xff");
        for bad in [
            b"d1:ai1e".as_slice(),
            b"i0ee",
            b"i-0e",
            b"08:a",
            b"99999999999999999999:a",
            &[b'l'; 64],
        ] {
            assert!(parse(bad).is_err());
        }
        assert!(parse(&[b'0'; 256 * 1024 + 1]).is_err());
    }
}
