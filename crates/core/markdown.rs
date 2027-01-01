//! Read-only Markdown recognition shared by Notes and clipboard previews.
//! Offsets for inline runs are UTF-16 so Notes can retain the original text.
//! Heading and list prefixes contain ASCII only.
pub mod table;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inline {
    Hidden,
    Code,
    Strong,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct List {
    pub depth: u8,
    pub ordered: bool,
    pub number: u16,
    pub parenthesis: bool,
}

pub fn heading(line: &str) -> Option<usize> {
    let n = line.bytes().take_while(|&v| v == b'#').count();
    ((1..=6).contains(&n) && line.as_bytes().get(n) == Some(&32)).then_some(n)
}

#[derive(Default)]
pub struct Fences(Option<(u8, usize)>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fence<'a> {
    Begin(&'a str),
    Body,
    End,
}

impl Fences {
    pub fn line<'a>(&mut self, line: &'a str) -> Option<Fence<'a>> {
        let content = line.trim_start();
        let head = content.bytes().next().unwrap_or(b' ');
        let depth = if matches!(head, 96 | b'~') {
            content.bytes().take_while(|&c| c == head).count()
        } else {
            0
        };
        if let Some((token, minimum)) = self.0 {
            if token == head && depth >= minimum && content[depth..].trim().is_empty() {
                self.0 = None;
                return Some(Fence::End);
            }
            return Some(Fence::Body);
        }
        if depth >= 3 {
            self.0 = Some((head, depth));
            return Some(Fence::Begin(
                content[depth..].split_whitespace().next().unwrap_or(""),
            ));
        }
        None
    }
}

#[derive(Default)]
pub struct Lists([(u16, u16); 9]);
impl Lists {
    pub fn parse(&mut self, line: &str) -> Option<(usize, List)> {
        let s = line.trim_start_matches([' ', '\t']);
        let digits = s.bytes().take_while(u8::is_ascii_digit).count();
        let delimiter = *s.as_bytes().get(digits)?;
        let kind = match (digits, delimiter) {
            (0, b'-' | b'*' | b'+') => 1,
            (1..=5, b'.' | b')') => 2,
            _ => return None,
        };
        let tail = &s[digits + 1..];
        let body = tail.trim_start_matches([' ', '\t']);
        if tail.len() == body.len() || body.chars().next().is_none_or(char::is_whitespace) {
            return None;
        }
        let spaces = line[..line.len() - s.len()]
            .bytes()
            .map(|b| if b == b'\t' { 4 } else { 1 })
            .sum::<usize>();
        let depth = (spaces / 2).min(8);
        let number = if kind == 1 {
            1
        } else if self.0[depth].0 == 2 {
            self.0[depth].1.saturating_add(1)
        } else {
            s[..digits].parse::<u32>().ok()?.min(65535) as u16
        };
        self.0[depth] = (kind, number);
        self.0[depth + 1..].fill((0, 0));
        Some((
            line.len() - body.len(),
            List {
                depth: depth as u8,
                ordered: kind == 2,
                number,
                parenthesis: delimiter == b')',
            },
        ))
    }
}

pub fn inline_spans(input: &[u16], span: &mut impl FnMut(usize, usize, Inline)) {
    let space = |c: u16| char::from_u32(c.into()).is_some_and(char::is_whitespace);
    if input.len() >= 4
        && input[0] == 60
        && input[3..].last() == Some(&62)
        && matches!(input[1], 66 | 98)
        && matches!(input[2], 82 | 114)
    {
        let inside = &input[3..input.len() - 1];
        if inside
            .strip_suffix(&[47])
            .unwrap_or(inside)
            .iter()
            .all(|&v| space(v))
        {
            span(0, input.len(), Inline::Hidden);
            return;
        }
    }
    let mut i = 0;
    while i < input.len() {
        match input[i] {
            92 => {
                if input
                    .get(i + 1)
                    .is_none_or(|&c| c < 128 && b"\\\x60*{}[]<>()#+-.!_|>".contains(&(c as u8)))
                {
                    span(i, i + 1, Inline::Hidden);
                    i += 2;
                } else {
                    i += 1;
                }
            }
            42 if input[i..].starts_with(&[42, 42])
                && (i == 0 || !matches!(input[i - 1], 42 | 92))
                && input.get(i + 2).is_some_and(|&v| v != 42 && !space(v)) =>
            {
                if let Some(end) = input[i + 2..]
                    .iter()
                    .position(|&v| v == 42)
                    .map(|k| i + 2 + k)
                {
                    if !space(input[end - 1])
                        && input[end..].starts_with(&[42, 42])
                        && input.get(end + 2) != Some(&42)
                        && !input[i + 2..end].contains(&96)
                    {
                        span(i, i + 2, Inline::Hidden);
                        span(i + 2, end, Inline::Strong);
                        span(end, end + 2, Inline::Hidden);
                        i = end + 2;
                        continue;
                    }
                }
                i += 2;
            }
            96 => {
                let n = input[i..].iter().take_while(|&&v| v == 96).count();
                let mut j = i + n;
                let mut close = None;
                while j < input.len() {
                    if input[j] != 96 {
                        j += 1;
                        continue;
                    }
                    let len = input[j..].iter().take_while(|&&v| v == 96).count();
                    if len == n {
                        close = Some(j);
                        break;
                    }
                    j += len;
                }
                if let Some(end) = close {
                    let value = &input[i + n..end];
                    let trim = usize::from(
                        value.first() == Some(&32)
                            && value.last() == Some(&32)
                            && value.iter().any(|&c| c != 32),
                    );
                    span(i, i + n + trim, Inline::Hidden);
                    span(i + n + trim, end - trim, Inline::Code);
                    span(end - trim, end + n, Inline::Hidden);
                    i = end + n;
                } else {
                    i += n;
                }
            }
            _ => i += 1,
        }
    }
}
