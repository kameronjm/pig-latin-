//! Single-pass, regex-free STEP Part 21 parser over bytes.

use crate::codec::{decode_bytes, text_from_bytes};
use crate::table::{TableBuilder, MIN_TABLE_ROWS};
use crate::{Entity, EntityId, StepError, StepFile, Value, MAX_ENTITY_ID};
use rustc_hash::FxHashMap;

/// Maximum nesting of lists and typed values. Deeper input is an error, never a stack overflow.
const MAX_DEPTH: usize = 256;

/// Internal failure: a syntax error at a byte offset, or a duplicate id.
enum Fail {
    At(usize, String),
    Dup(EntityId),
}

type R<T> = Result<T, Fail>;

/// Parses a whole STEP Part 21 file.
pub(crate) fn parse_file(input: &[u8]) -> Result<StepFile, StepError> {
    // One instance per line is typical, so the line count sizes the stores up front.
    let estimate = memchr::memchr_iter(b'\n', input).count() + 1;
    let mut p = Parser {
        input,
        pos: 0,
        header: Vec::new(),
        entities: Vec::with_capacity(estimate),
        index: FxHashMap::with_capacity_and_hasher(estimate, Default::default()),
        max_id: 0,
    };
    // A UTF-8 byte order mark may precede the file.
    if input.starts_with(&[0xEF, 0xBB, 0xBF]) {
        p.pos = 3;
    }
    match p.file() {
        Ok(()) => Ok(StepFile {
            header: p.header,
            entities: p.entities,
            index: p.index,
            next_id: p.max_id.saturating_add(1),
        }),
        Err(Fail::At(pos, msg)) => Err(StepError::Parse {
            line: line_of(input, pos),
            msg,
        }),
        Err(Fail::Dup(id)) => Err(StepError::DuplicateId(id)),
    }
}

/// 1-based line number of byte offset `pos`. `\n`, `\r\n` and lone `\r` all end a line.
fn line_of(input: &[u8], pos: usize) -> usize {
    let end = pos.min(input.len());
    let mut line = 1;
    for i in 0..end {
        match input[i] {
            b'\n' => line += 1,
            b'\r' if input.get(i + 1) != Some(&b'\n') => line += 1,
            _ => {}
        }
    }
    line
}

fn is_name_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn is_name_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Uppercased copy of an ASCII name (names are validated ASCII before this is called).
fn upper(bytes: &[u8]) -> String {
    std::str::from_utf8(bytes)
        .unwrap_or_default()
        .to_ascii_uppercase()
}

struct Parser<'a> {
    input: &'a [u8],
    pos: usize,
    header: Vec<Entity>,
    entities: Vec<Option<Entity>>,
    index: FxHashMap<EntityId, usize>,
    max_id: EntityId,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.input.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<u8> {
        self.input.get(self.pos + offset).copied()
    }

    fn fail<T>(&self, pos: usize, msg: impl Into<String>) -> R<T> {
        Err(Fail::At(pos, msg.into()))
    }

    /// Skips whitespace (space, tab, CR, LF) and `/* ... */` comments.
    fn skip_space(&mut self) -> R<()> {
        loop {
            match self.peek() {
                Some(b' ' | b'\t' | b'\r' | b'\n') => self.pos += 1,
                Some(b'/') if self.peek_at(1) == Some(b'*') => {
                    let start = self.pos;
                    let body = &self.input[self.pos + 2..];
                    match memchr::memmem::find(body, b"*/") {
                        Some(off) => self.pos += 2 + off + 2,
                        None => return self.fail(start, "unterminated comment"),
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    /// Expects `c` after optional space.
    fn expect_char(&mut self, c: u8) -> R<()> {
        self.skip_space()?;
        if self.peek() == Some(c) {
            self.pos += 1;
            Ok(())
        } else {
            self.fail(self.pos, format!("expected '{}'", char::from(c)))
        }
    }

    /// Identifier-like word for structural keywords: letters, digits, `_` and `-`.
    fn peek_word(&self) -> &'a [u8] {
        let input = self.input;
        let mut end = self.pos;
        while let Some(&c) = input.get(end) {
            if c.is_ascii_alphanumeric() || c == b'_' || c == b'-' {
                end += 1;
            } else {
                break;
            }
        }
        &input[self.pos..end]
    }

    fn read_word(&mut self) -> &'a [u8] {
        let word = self.peek_word();
        self.pos += word.len();
        word
    }

    /// Expects the keyword `word` followed by `;`.
    fn expect_keyword(&mut self, word: &str) -> R<()> {
        self.skip_space()?;
        let start = self.pos;
        if !self.read_word().eq_ignore_ascii_case(word.as_bytes()) {
            return self.fail(start, format!("expected {word};"));
        }
        self.expect_char(b';')
    }

    /// Reads an instance type name (uppercased).
    fn read_name(&mut self) -> R<String> {
        self.skip_space()?;
        let start = self.pos;
        match self.peek() {
            Some(c) if is_name_start(c) => {}
            _ => return self.fail(start, "expected a name"),
        }
        while self.peek().is_some_and(is_name_char) {
            self.pos += 1;
        }
        Ok(upper(&self.input[start..self.pos]))
    }

    /// Reads decimal digits; returns how many were read.
    fn digits(&mut self) -> usize {
        let start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.pos += 1;
        }
        self.pos - start
    }

    /// Reads a positive entity id after `#` (the `#` is already consumed).
    fn read_id(&mut self, start: usize) -> R<EntityId> {
        let begin = self.pos;
        let mut id: EntityId = 0;
        while let Some(c) = self.peek().filter(u8::is_ascii_digit) {
            id = match id
                .checked_mul(10)
                .and_then(|v| v.checked_add(EntityId::from(c - b'0')))
            {
                Some(v) => v,
                None => return self.fail(start, "entity id too large"),
            };
            self.pos += 1;
        }
        if self.pos == begin {
            return self.fail(start, "expected an entity id after '#'");
        }
        if id > MAX_ENTITY_ID {
            return self.fail(start, "entity id too large");
        }
        if id == 0 {
            return self.fail(start, "entity id must be a positive integer");
        }
        Ok(id)
    }

    fn file(&mut self) -> R<()> {
        self.expect_keyword("ISO-10303-21")?;
        self.expect_keyword("HEADER")?;
        loop {
            self.skip_space()?;
            let start = self.pos;
            if self.peek().is_none() {
                return self.fail(
                    start,
                    "unexpected end of file in HEADER section, missing ENDSEC;",
                );
            }
            if self.peek_word().eq_ignore_ascii_case(b"ENDSEC") {
                self.read_word();
                self.expect_char(b';')?;
                break;
            }
            let entity = self.instance_at(start, |p| p.simple_instance(0))?;
            self.header.push(entity);
        }

        let mut saw_data = false;
        loop {
            self.skip_space()?;
            let start = self.pos;
            if self.peek().is_none() {
                let msg = if saw_data {
                    "unexpected end of file, missing END-ISO-10303-21;"
                } else {
                    "missing DATA; section"
                };
                return self.fail(start, msg);
            }
            let word = self.peek_word();
            if word.eq_ignore_ascii_case(b"DATA") {
                self.read_word();
                self.expect_char(b';')?;
                self.data_section()?;
                saw_data = true;
            } else if word.eq_ignore_ascii_case(b"END-ISO-10303-21") {
                if !saw_data {
                    return self.fail(start, "missing DATA; section");
                }
                self.read_word();
                self.expect_char(b';')?;
                return Ok(());
            } else {
                return self.fail(start, "expected DATA; or END-ISO-10303-21;");
            }
        }
    }

    /// Parses instances up to and including `ENDSEC;`.
    fn data_section(&mut self) -> R<()> {
        loop {
            self.skip_space()?;
            let start = self.pos;
            match self.peek() {
                None => return self.fail(start, "unexpected end of file, missing ENDSEC;"),
                Some(b'#') => {
                    let entity = self.instance_at(start, |p| p.data_instance())?;
                    self.store_data(entity)?;
                }
                Some(_) => {
                    if self.peek_word().eq_ignore_ascii_case(b"ENDSEC") {
                        self.read_word();
                        return self.expect_char(b';');
                    }
                    return self.fail(start, "expected an instance or ENDSEC;");
                }
            }
        }
    }

    /// Runs an instance parser; every syntax error it reports is located at the instance start.
    fn instance_at<T>(&mut self, start: usize, f: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        f(self).map_err(|fail| match fail {
            Fail::At(_, msg) => Fail::At(start, msg),
            dup => dup,
        })
    }

    fn store_data(&mut self, entity: Entity) -> R<()> {
        if self.index.contains_key(&entity.id) {
            return Err(Fail::Dup(entity.id));
        }
        self.max_id = self.max_id.max(entity.id);
        self.index.insert(entity.id, self.entities.len());
        self.entities.push(Some(entity));
        Ok(())
    }

    /// `#id = NAME(params);` or `#id = (NAME(params) NAME(params) ...);`
    fn data_instance(&mut self) -> R<Entity> {
        let start = self.pos;
        self.pos += 1; // '#'
        let id = self.read_id(start)?;
        self.expect_char(b'=')?;
        self.skip_space()?;
        match self.peek() {
            Some(b'(') => {
                self.pos += 1;
                let mut parts = Vec::new();
                loop {
                    self.skip_space()?;
                    match self.peek() {
                        Some(b')') => {
                            self.pos += 1;
                            break;
                        }
                        Some(c) if is_name_start(c) => {
                            let name = self.read_name()?;
                            self.expect_char(b'(')?;
                            let params = self.list_body(0)?;
                            parts.push((name, params));
                        }
                        _ => return self.fail(self.pos, "expected a complex instance part or ')'"),
                    }
                }
                self.expect_char(b';')?;
                let mut parts = parts.into_iter();
                let Some((type_name, args)) = parts.next() else {
                    return self.fail(start, "empty complex instance");
                };
                Ok(Entity {
                    id,
                    type_name,
                    args,
                    extra_parts: parts.collect(),
                })
            }
            Some(c) if is_name_start(c) => {
                let mut entity = self.simple_instance(id)?;
                entity.id = id;
                Ok(entity)
            }
            _ => self.fail(self.pos, "expected an instance type name or '('"),
        }
    }

    /// `NAME(params);` with no id (header entities and simple data instances).
    fn simple_instance(&mut self, id: EntityId) -> R<Entity> {
        let type_name = self.read_name()?;
        self.expect_char(b'(')?;
        let args = self.list_body(0)?;
        self.expect_char(b';')?;
        Ok(Entity {
            id,
            type_name,
            args,
            extra_parts: Vec::new(),
        })
    }

    /// Parses a parameter list; the opening `(` is already consumed. Consumes the `)`.
    fn list_body(&mut self, depth: usize) -> R<Vec<Value>> {
        let mut items = Vec::new();
        self.skip_space()?;
        if self.peek() == Some(b')') {
            self.pos += 1;
            return Ok(items);
        }
        loop {
            items.push(self.value(depth)?);
            self.skip_space()?;
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b')') => {
                    self.pos += 1;
                    return Ok(items);
                }
                _ => return self.fail(self.pos, "expected ',' or ')'"),
            }
        }
    }

    fn value(&mut self, depth: usize) -> R<Value> {
        self.skip_space()?;
        let start = self.pos;
        let Some(c) = self.peek() else {
            return self.fail(start, "unexpected end of file in parameter list");
        };
        match c {
            b'$' => {
                self.pos += 1;
                Ok(Value::Null)
            }
            b'*' => {
                self.pos += 1;
                Ok(Value::Derived)
            }
            b'\'' => self.string_literal(),
            b'"' => self.binary_literal(),
            b'#' => {
                self.pos += 1;
                Ok(Value::Ref(self.read_id(start)?))
            }
            b'(' => {
                if depth >= MAX_DEPTH {
                    return self.fail(start, "parameter nesting too deep");
                }
                self.pos += 1;
                if depth + 1 < MAX_DEPTH {
                    let body = self.pos;
                    if let Some(value) = self.number_rows() {
                        return Ok(value);
                    }
                    self.pos = body;
                }
                Ok(Value::List(self.list_body(depth + 1)?))
            }
            _ if self.at_number() => self.number(),
            b'.' => self.enumeration(),
            c if is_name_start(c) => self.typed(depth),
            other => self.fail(start, format!("unexpected character 0x{other:02X}")),
        }
    }

    /// True at the first character of a number. A `.` starts one only before a digit; otherwise it
    /// starts an enumeration.
    fn at_number(&self) -> bool {
        match self.peek() {
            Some(b'+' | b'-' | b'0'..=b'9') => true,
            Some(b'.') => self.peek_at(1).is_some_and(|d| d.is_ascii_digit()),
            _ => false,
        }
    }

    /// Reads a list of equally long rows of numbers straight into one array (v0.5.0); its opening
    /// `(` is already consumed. The result is a `Table`, or a `List` if there are only a few rows.
    /// `None` if the list is anything else or malformed: the caller then goes back to its start and
    /// reads it as an ordinary list, which also words the error.
    fn number_rows(&mut self) -> Option<Value> {
        let mut table = TableBuilder::default();
        loop {
            self.skip_space().ok()?;
            if self.peek() != Some(b'(') {
                return None;
            }
            self.pos += 1;
            loop {
                self.skip_space().ok()?;
                if !self.at_number() {
                    return None;
                }
                table.push(&self.number().ok()?)?;
                self.skip_space().ok()?;
                let end = self.peek();
                self.pos += 1;
                match end {
                    Some(b',') => {}
                    Some(b')') => break,
                    _ => return None,
                }
            }
            table.end_row()?;
            self.skip_space().ok()?;
            let end = self.peek();
            self.pos += 1;
            match end {
                Some(b',') => {}
                Some(b')') => break,
                _ => return None,
            }
        }
        let table = table.finish()?;
        Some(if table.len() < MIN_TABLE_ROWS {
            Value::List(table.to_rows())
        } else {
            Value::Table(Box::new(table))
        })
    }

    /// `NAME(param)`; the name is uppercased.
    fn typed(&mut self, depth: usize) -> R<Value> {
        let start = self.pos;
        if depth >= MAX_DEPTH {
            return self.fail(start, "parameter nesting too deep");
        }
        let name = self.read_name()?;
        self.expect_char(b'(')?;
        let mut inner = self.list_body(depth + 1)?;
        if inner.len() != 1 {
            return self.fail(
                start,
                format!("typed value {name} needs exactly one argument"),
            );
        }
        let Some(value) = inner.pop() else {
            return self.fail(
                start,
                format!("typed value {name} needs exactly one argument"),
            );
        };
        Ok(Value::Typed(name, Box::new(value)))
    }

    /// Number: integer (`12`, `-3`, `+7`) or real (`1.`, `.5`, `1.E-05`, `2.5e3`, `1E5`).
    fn number(&mut self) -> R<Value> {
        let start = self.pos;
        if matches!(self.peek(), Some(b'+' | b'-')) {
            self.pos += 1;
        }
        let before = self.digits();
        let mut is_real = false;
        let mut after = 0;
        if self.peek() == Some(b'.') {
            is_real = true;
            self.pos += 1;
            after = self.digits();
        }
        if before + after == 0 {
            return self.fail(start, "invalid number");
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            let mut j = self.pos + 1;
            if matches!(self.input.get(j), Some(b'+' | b'-')) {
                j += 1;
            }
            if self.input.get(j).is_some_and(u8::is_ascii_digit) {
                is_real = true;
                self.pos = j;
                self.digits();
            }
        }
        let text = match std::str::from_utf8(&self.input[start..self.pos]) {
            Ok(t) => t,
            Err(_) => return self.fail(start, "invalid number"),
        };
        if !is_real {
            if let Ok(i) = text.parse::<i64>() {
                return Ok(Value::Integer(i));
            }
            // Out of i64 range: keep the magnitude as a real rather than failing.
        }
        match text.parse::<f64>() {
            Ok(x) => Ok(Value::Real(x)),
            Err(_) => self.fail(start, "invalid number"),
        }
    }

    /// `.NAME.` enumeration or boolean; stored uppercase without dots.
    fn enumeration(&mut self) -> R<Value> {
        let start = self.pos;
        self.pos += 1;
        let name_start = self.pos;
        while self.peek().is_some_and(is_name_char) {
            self.pos += 1;
        }
        if self.pos == name_start || self.peek() != Some(b'.') {
            return self.fail(start, "invalid enumeration");
        }
        let name = upper(&self.input[name_start..self.pos]);
        self.pos += 1;
        Ok(Value::Enum(name))
    }

    /// `'...'` with `''` as an escaped quote.
    fn string_literal(&mut self) -> R<Value> {
        let start = self.pos;
        let body = start + 1;
        let mut i = body;
        loop {
            let Some(off) = memchr::memchr(b'\'', &self.input[i..]) else {
                return self.fail(start, "unterminated string literal");
            };
            let q = i + off;
            if self.input.get(q + 1) == Some(&b'\'') {
                i = q + 2;
            } else {
                self.pos = q + 1;
                return Ok(Value::String(decode_bytes(&self.input[body..q])));
            }
        }
    }

    /// `"..."`, kept as text.
    fn binary_literal(&mut self) -> R<Value> {
        let start = self.pos;
        let body = start + 1;
        let Some(off) = memchr::memchr(b'"', &self.input[body..]) else {
            return self.fail(start, "unterminated binary literal");
        };
        let q = body + off;
        self.pos = q + 1;
        Ok(Value::Binary(text_from_bytes(&self.input[body..q])))
    }
}
