//! PresetArchive's header peek: Newtonsoft's JsonTextReader as far as it reads.

/// RootType.Saber: PeekHeader's default.
pub(super) const SABER: i32 = 0;

/// The reader threw: PresetsStorage takes the default.
#[derive(Debug)]
pub(super) struct JsonReaderException;

type Read<T> = Result<T, JsonReaderException>;

#[derive(Debug, PartialEq)]
enum Token {
    StartObject,
    EndObject,
    StartArray,
    EndArray,
    Name(String),
    /// None: past Int32 (Convert.ToInt32 throws).
    Integer(Option<i32>),
    /// A string, float, boolean or null.
    Primitive,
}

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    in_object: Vec<bool>,
}

impl Reader<'_> {
    fn skip_space(&mut self) -> Read<()> {
        loop {
            match self.text.get(self.at) {
                Some(b' ' | b'\t' | b'\r' | b'\n' | b',') => self.at += 1,
                Some(b'/') => match self.text.get(self.at + 1) {
                    Some(b'/') => {
                        while self.text.get(self.at).is_some_and(|&byte| byte != b'\n') {
                            self.at += 1;
                        }
                    }
                    Some(b'*') => {
                        let end = self.text[self.at + 2..]
                            .windows(2)
                            .position(|pair| pair == b"*/")
                            .ok_or(JsonReaderException)?;
                        self.at += 2 + end + 2;
                    }
                    _ => return Err(JsonReaderException),
                },
                _ => return Ok(()),
            }
        }
    }

    fn byte(&mut self) -> Read<u8> {
        let byte = *self.text.get(self.at).ok_or(JsonReaderException)?;
        self.at += 1;
        Ok(byte)
    }

    fn string(&mut self, quote: u8) -> Read<String> {
        let mut out = Vec::new();
        self.at += 1;
        loop {
            match self.byte()? {
                b'\\' => match self.byte()? {
                    b'u' => {
                        let hex = self
                            .text
                            .get(self.at..self.at + 4)
                            .ok_or(JsonReaderException)?;
                        let hex = std::str::from_utf8(hex).map_err(|_| JsonReaderException)?;
                        let code = u32::from_str_radix(hex, 16).map_err(|_| JsonReaderException)?;
                        self.at += 4;
                        let character = char::from_u32(code).unwrap_or('\u{fffd}');
                        out.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
                    }
                    b'b' => out.push(8),
                    b'f' => out.push(12),
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    other => out.push(other),
                },
                byte if byte == quote => return Ok(String::from_utf8_lossy(&out).into_owned()),
                byte => out.push(byte),
            }
        }
    }

    fn number(&mut self) -> Read<Token> {
        let start = self.at;
        while self
            .text
            .get(self.at)
            .is_some_and(|byte| matches!(byte, b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'))
        {
            self.at += 1;
        }
        let number =
            std::str::from_utf8(&self.text[start..self.at]).map_err(|_| JsonReaderException)?;
        if number.contains(['.', 'e', 'E']) {
            number.parse::<f64>().map_err(|_| JsonReaderException)?;
            return Ok(Token::Primitive);
        }
        let digits = number.strip_prefix('-').unwrap_or(number);
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(JsonReaderException);
        }
        Ok(Token::Integer(number.parse::<i32>().ok()))
    }

    /// None: the end of the text.
    fn next(&mut self) -> Read<Option<Token>> {
        self.skip_space()?;
        let Some(&byte) = self.text.get(self.at) else {
            return Ok(None);
        };
        let token = match byte {
            b'{' | b'[' => {
                self.at += 1;
                self.in_object.push(byte == b'{');
                if byte == b'{' {
                    Token::StartObject
                } else {
                    Token::StartArray
                }
            }
            b'}' | b']' => {
                self.at += 1;
                self.in_object.pop().ok_or(JsonReaderException)?;
                if byte == b'}' {
                    Token::EndObject
                } else {
                    Token::EndArray
                }
            }
            b'"' | b'\'' => {
                let text = self.string(byte)?;
                self.skip_space()?;
                if self.in_object.last() == Some(&true) && self.text.get(self.at) == Some(&b':') {
                    self.at += 1;
                    Token::Name(text)
                } else {
                    Token::Primitive
                }
            }
            b'-' | b'0'..=b'9' => self.number()?,
            b't' | b'f' | b'n' => {
                let word = [&b"true"[..], b"false", b"null"]
                    .into_iter()
                    .find(|word| self.text[self.at..].starts_with(word))
                    .ok_or(JsonReaderException)?;
                self.at += word.len();
                Token::Primitive
            }
            _ => return Err(JsonReaderException),
        };
        Ok(Some(token))
    }

    /// JsonReader.Skip on the token just read.
    fn skip(&mut self, token: &Token) -> Read<()> {
        if !matches!(token, Token::StartObject | Token::StartArray) {
            return Ok(());
        }
        let depth = self.in_object.len();
        while self.in_object.len() >= depth {
            self.next()?.ok_or(JsonReaderException)?;
        }
        Ok(())
    }
}

/// PresetArchive.ReadHeaderFromHead's RootType.
pub(super) fn read_header(text: &[u8]) -> Read<i32> {
    let text = text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(text);
    let mut reader = Reader {
        text,
        at: 0,
        in_object: Vec::new(),
    };
    if reader.next()? != Some(Token::StartObject) {
        return Ok(SABER);
    }
    loop {
        let Some(Token::Name(name)) = reader.next()? else {
            return Ok(SABER);
        };
        if name == "ModVersion" {
            // ReadAsString takes no object or array
            match reader.next()? {
                Some(Token::StartObject | Token::StartArray) => return Err(JsonReaderException),
                Some(_) => continue,
                None => return Ok(SABER),
            }
        }
        let Some(value) = reader.next()? else {
            return Ok(SABER);
        };
        if name == "RootSettings" && value == Token::StartObject {
            return read_root_type(&mut reader);
        }
        if matches!(value, Token::StartObject | Token::StartArray) {
            return Ok(SABER);
        }
    }
}

/// PresetArchive.ReadRootType: the first integer `Type`.
fn read_root_type(reader: &mut Reader) -> Read<i32> {
    loop {
        let Some(Token::Name(name)) = reader.next()? else {
            return Ok(SABER);
        };
        let Some(value) = reader.next()? else {
            return Ok(SABER);
        };
        if let (true, Token::Integer(root)) = (name == "Type", &value) {
            return root.ok_or(JsonReaderException);
        }
        reader.skip(&value)?;
    }
}
