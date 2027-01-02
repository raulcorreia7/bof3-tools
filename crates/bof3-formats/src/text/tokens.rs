// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Versioned text codecs for the US disc. A record includes its controls, terminators and padding.

use bof3_emi::text::codec::{self, Encoding};

use super::layout::code;
use crate::error::{Error, Result};

/// How the consumer delimits a record and reads its characters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Form {
    /// A scene slot can end at a page or box boundary.
    Dialogue,
    /// A terminated message in a shared resource table.
    Message,
    /// A fixed name field, including zero padding.
    Name,
    /// A scanned span bounded by its field or a pointer table.
    Span,
    /// A terminated ASCII credit.
    Ascii,
    /// A memory card title with fullwidth Shift JIS characters and format arguments.
    SaveTitle,
}

/// A token whose spelling preserves the original operand or unknown byte.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Token {
    Glyph(char),
    Control(String),
    Style(u8),
    Argument,
    Unknown(u8),
}

impl Token {
    /// The spelling inside braces, absent for literal characters.
    pub fn marker(&self) -> Option<String> {
        match self {
            Self::Glyph(_) => None,
            Self::Control(tag) => Some(tag.clone()),
            Self::Style(value) => Some(format!("STYLE0F:{value:02x}")),
            Self::Argument => Some("ARG".into()),
            Self::Unknown(byte) => Some(format!("RAW:{byte:02x}")),
        }
    }
}

impl Form {
    /// Version of the token spellings and boundary rules.
    pub const VERSION: u32 = 1;

    /// Encoding identifier in the inventory.
    pub fn name(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Ascii => "ascii",
            Self::SaveTitle => "shift-jis-format",
            _ => "message",
        }
    }

    fn encoding(self) -> Encoding {
        match self {
            Self::Name => Encoding::Name,
            Self::Ascii | Self::SaveTitle => Encoding::Ascii,
            _ => Encoding::Message,
        }
    }

    /// Rejects partial commands and missing terminators. A zero operand belongs to its command.
    pub fn decode(self, raw: &[u8]) -> Result<Vec<Token>> {
        let encoding = self.encoding();
        let mut tokens = Vec::new();
        let mut remaining = raw;
        let mut last = None;
        while let Some((&byte, rest)) = remaining.split_first() {
            last = Some(byte);
            if self == Self::SaveTitle && byte != 0 {
                let pair = remaining.first_chunk().ok_or_else(|| Error::Import("short save title character".into()))?;
                tokens.push(title_token(*pair)?);
                remaining = &remaining[2..];
                continue;
            }
            if let Some(ch) = encoding.glyph(byte).filter(|&ch| ch != '{') {
                tokens.push(Token::Glyph(ch));
                remaining = rest;
                continue;
            }
            let style = encoding == Encoding::Message && byte == code::STYLE;
            let size = 1 + usize::from(style || encoding.operands().iter().any(|&(op, _)| op == byte));
            let command = remaining.get(..size).ok_or_else(|| Error::Import(format!("missing operand for {byte:02x}")))?;
            tokens.push(if style { Token::Style(command[1]) } else { control(encoding, command) });
            remaining = &remaining[size..];
        }
        let boundary = self == Self::Dialogue && (matches!(last, Some(code::BOXEND | code::PAGE)) || (last == Some(code::BOX) && tokens.len() == 1));
        if raw.is_empty() || (!matches!(self, Self::Span | Self::Name) && !boundary && last != Some(code::END)) {
            return Err(Error::Import("unterminated text record".into()));
        }
        Ok(tokens)
    }

    /// Trailing fill bytes after a fixed name's first terminator. A zero operand is part of its command.
    pub fn padding(self, tokens: &[Token]) -> usize {
        if self != Self::Name {
            return 0;
        }
        let zeros = tokens.iter().rev().take_while(|token| matches!(token, Token::Control(tag) if tag == "END")).count();
        zeros.saturating_sub(1)
    }

    /// The original bytes of a validated token stream.
    pub fn encode(self, tokens: &[Token]) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        for token in tokens {
            match token {
                Token::Glyph(ch) if self == Self::SaveTitle => out.extend(title_pair(*ch)?),
                Token::Glyph(ch) => out.extend(codec::encode(self.encoding(), &ch.to_string())?),
                Token::Control(tag) => out.extend(codec::encode(self.encoding(), &format!("{{{tag}}}"))?),
                Token::Style(value) => out.extend([code::STYLE, *value]),
                Token::Argument => out.extend(b"%s"),
                Token::Unknown(byte) => out.push(*byte),
            }
        }
        if self.decode(&out)? != tokens {
            return Err(Error::Import("tokens change meaning when encoded".into()));
        }
        Ok(out)
    }

    /// Checks lossless decoding and returns the verified tokens for the catalog.
    pub fn validate(self, raw: &[u8]) -> Result<Vec<Token>> {
        let tokens = self.decode(raw)?;
        if self.encode(&tokens)? != raw {
            return Err(Error::Import("text does not reproduce its bytes".into()));
        }
        Ok(tokens)
    }
}

fn control(encoding: Encoding, command: &[u8]) -> Token {
    let text = codec::decode(encoding, command);
    if text.starts_with("{RAW:") { Token::Unknown(command[0]) } else { Token::Control(text[1..text.len() - 1].into()) }
}

const MARKS: [(u8, char); 4] = [(0x40, ' '), (0x44, '.'), (0x69, '('), (0x6a, ')')];

fn title_token(pair: [u8; 2]) -> Result<Token> {
    let glyph = match pair {
        [b'%', b's'] => return Ok(Token::Argument),
        [0x81, lo] => MARKS.iter().find(|&&(byte, _)| byte == lo).map(|&(_, ch)| ch),
        [0x82, lo @ 0x4f..=0x58] => Some(char::from(lo - 0x4f + b'0')),
        [0x82, lo @ 0x60..=0x79] => Some(char::from(lo - 0x60 + b'A')),
        [0x82, lo @ 0x81..=0x9a] => Some(char::from(lo - 0x81 + b'a')),
        _ => None,
    };
    glyph.map(Token::Glyph).ok_or_else(|| Error::Import(format!("unmapped save title pair {pair:02x?}")))
}

fn title_pair(ch: char) -> Result<[u8; 2]> {
    match ch {
        '0'..='9' => Ok([0x82, ch as u8 - b'0' + 0x4f]),
        'A'..='Z' => Ok([0x82, ch as u8 - b'A' + 0x60]),
        'a'..='z' => Ok([0x82, ch as u8 - b'a' + 0x81]),
        _ => MARKS.iter().find(|&&(_, glyph)| glyph == ch).map(|&(byte, _)| [0x81, byte]).ok_or_else(|| Error::Import(format!("unmapped save title glyph {ch:?}"))),
    }
}
