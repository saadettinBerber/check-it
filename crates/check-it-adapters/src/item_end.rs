//! Lexical scanner that finds the closing line of a Rust item.

/// Returns the 1-based line where the item starting at `start_line` ends.
pub fn item_end(source: &str, start_line: usize) -> usize {
    if start_line == 0 {
        return 0;
    }
    let Some(start_offset) = line_start_offset(source, start_line) else {
        return start_line;
    };
    let mut scanner = Scanner::new(source, start_offset, start_line);
    scanner.scan_item_end()
}

fn line_start_offset(source: &str, target_line: usize) -> Option<usize> {
    if target_line == 1 {
        return Some(0);
    }
    let mut line = 1;
    for (idx, byte) in source.bytes().enumerate() {
        if byte == b'\n' {
            line += 1;
            if line == target_line && idx + 1 < source.len() {
                return Some(idx + 1);
            }
        }
    }
    None
}

struct Scanner<'a> {
    source: &'a str,
    bytes: &'a [u8],
    pos: usize,
    line: usize,
    brace_depth: usize,
    paren_or_bracket: usize,
    saw_open: bool,
}

impl<'a> Scanner<'a> {
    fn new(source: &'a str, pos: usize, line: usize) -> Self {
        Self {
            source,
            bytes: source.as_bytes(),
            pos,
            line,
            brace_depth: 0,
            paren_or_bracket: 0,
            saw_open: false,
        }
    }

    fn scan_item_end(&mut self) -> usize {
        while let Some(&byte) = self.bytes.get(self.pos) {
            if let Some(end_line) = self.step(byte) {
                return end_line;
            }
        }
        self.source.lines().count().max(self.line)
    }

    fn step(&mut self, byte: u8) -> Option<usize> {
        if self.skip_trivia_or_literal(byte) {
            return None;
        }
        self.step_code_byte(byte)
    }

    fn skip_trivia_or_literal(&mut self, byte: u8) -> bool {
        match byte {
            b'/' if self.peek(1) == Some(b'/') => self.skip_line_comment(),
            b'/' if self.peek(1) == Some(b'*') => self.skip_block_comment(),
            b'"' => self.skip_normal_string(),
            b'\'' => self.skip_char_or_lifetime(),
            b'r' => return self.try_skip_raw_string(),
            _ => return false,
        }
        true
    }

    fn step_code_byte(&mut self, byte: u8) -> Option<usize> {
        self.pos += 1;
        match byte {
            b'\n' => self.line += 1,
            b'(' | b'[' => self.paren_or_bracket += 1,
            b')' | b']' => self.paren_or_bracket = self.paren_or_bracket.saturating_sub(1),
            b'{' => {
                self.saw_open = true;
                self.brace_depth += 1;
            }
            b'}' => return self.close_brace(),
            b';' if !self.saw_open && self.paren_or_bracket == 0 => return Some(self.line),
            _ => {}
        }
        None
    }

    fn close_brace(&mut self) -> Option<usize> {
        if self.saw_open && self.brace_depth > 0 {
            self.brace_depth -= 1;
            if self.brace_depth == 0 {
                return Some(self.line);
            }
        }
        None
    }

    fn skip_line_comment(&mut self) {
        self.pos += 2;
        while let Some(&byte) = self.bytes.get(self.pos) {
            if byte == b'\n' {
                break;
            }
            self.pos += 1;
        }
    }

    fn skip_block_comment(&mut self) {
        self.pos += 2;
        let mut depth = 1usize;
        while self.pos < self.bytes.len() && depth > 0 {
            depth = self.advance_block_comment(depth);
        }
    }

    fn advance_block_comment(&mut self, depth: usize) -> usize {
        let byte = self.bytes[self.pos];
        if byte == b'/' && self.peek(1) == Some(b'*') {
            self.pos += 2;
            return depth + 1;
        }
        if byte == b'*' && self.peek(1) == Some(b'/') {
            self.pos += 2;
            return depth - 1;
        }
        if byte == b'\n' {
            self.line += 1;
        }
        self.pos += 1;
        depth
    }

    fn skip_normal_string(&mut self) {
        self.pos += 1;
        while let Some(&byte) = self.bytes.get(self.pos) {
            if byte == b'\\' {
                self.skip_escape();
                continue;
            }
            self.pos += 1;
            if byte == b'\n' {
                self.line += 1;
            } else if byte == b'"' {
                break;
            }
        }
    }

    fn skip_escape(&mut self) {
        if self.peek(1) == Some(b'\n') {
            self.line += 1;
        }
        self.pos = (self.pos + 2).min(self.bytes.len());
    }

    fn try_skip_raw_string(&mut self) -> bool {
        let Some((content_start, hashes)) = self.match_raw_string_prefix() else {
            return false;
        };
        self.pos = content_start;
        while let Some(&byte) = self.bytes.get(self.pos) {
            if byte == b'"' && self.has_hashes(self.pos + 1, hashes) {
                self.pos += 1 + hashes;
                break;
            }
            if byte == b'\n' {
                self.line += 1;
            }
            self.pos += 1;
        }
        true
    }

    fn match_raw_string_prefix(&self) -> Option<(usize, usize)> {
        let mut cursor = self.pos + 1;
        let mut hashes = 0;
        while self.bytes.get(cursor) == Some(&b'#') {
            hashes += 1;
            cursor += 1;
        }
        if self.bytes.get(cursor) == Some(&b'"') {
            Some((cursor + 1, hashes))
        } else {
            None
        }
    }

    fn has_hashes(&self, start: usize, count: usize) -> bool {
        let Some(end) = start.checked_add(count) else {
            return false;
        };
        let Some(slice) = self.bytes.get(start..end) else {
            return false;
        };
        slice.iter().all(|&byte| byte == b'#')
    }

    fn skip_char_or_lifetime(&mut self) {
        self.pos += 1;
        if self.bytes.get(self.pos) == Some(&b'\\') {
            self.skip_char_escape();
            return;
        }
        if let Some(ch) = self.source[self.pos..].chars().next() {
            let after = self.pos + ch.len_utf8();
            if self.bytes.get(after) == Some(&b'\'') {
                self.pos = after + 1;
            }
        }
    }

    fn skip_char_escape(&mut self) {
        self.pos += 1;
        while let Some(&byte) = self.bytes.get(self.pos) {
            if byte == b'\\' {
                self.pos = (self.pos + 2).min(self.bytes.len());
                continue;
            }
            self.pos += 1;
            if byte == b'\'' || byte == b'\n' {
                break;
            }
        }
    }

    fn peek(&self, offset: usize) -> Option<u8> {
        self.bytes.get(self.pos + offset).copied()
    }
}
