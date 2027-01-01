//! Simple pipe tables with UTF-16 row, cell and separator coordinates.
use super::Fences;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug)]
pub struct Cell {
    pub at: i32,
    pub value: String,
}
#[derive(Debug)]
pub struct Source {
    pub start: i32,
    pub end: i32,
    pub cells: Vec<Cell>,
    pub pipes: Vec<usize>,
}
#[derive(Debug)]
pub struct Table {
    pub columns: Vec<Align>,
    pub lines: Vec<Source>,
}

fn run(bytes: &[u8], i: usize) -> usize {
    bytes[i..].iter().take_while(|&&b| b == bytes[i]).count()
}
pub fn code_end(bytes: &[u8], start: usize) -> Option<(usize, usize)> {
    if bytes.get(start) != Some(&96) {
        return None;
    }
    let n = run(bytes, start);
    let mut j = start + n;
    while j < bytes.len() {
        if bytes[j] != b'`' {
            j += 1;
            continue;
        }
        let len = run(bytes, j);
        if len == n {
            return Some((j, n));
        }
        j += len;
    }
    None
}

// Accept optional outer delimiters and escaped pipes. A literal pipe inside
// matched backticks is not a column boundary, even for multi-backtick spans.
fn split(line: &str, start: i32) -> Option<Source> {
    if !line.contains('|') {
        return None;
    }
    let bytes = line.as_bytes();
    let mut pipes = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'`' => i = code_end(bytes, i).map_or_else(|| i + run(bytes, i), |(j, n)| j + n),
            b'|' => {
                pipes.push(i);
                if pipes.len() > 129 {
                    return None;
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    let first = *pipes.first()?;
    let last = *pipes.last()?;
    let mut pos = if line[..first].trim().is_empty() {
        first + 1
    } else {
        0
    };
    let end = if last >= pos && line[last + 1..].trim().is_empty() {
        last
    } else {
        line.len()
    };
    if pos == end && first == last {
        return None;
    }
    let mut cells = Vec::new();
    let mut index = start + line[..pos].encode_utf16().count() as i32;
    for &p in pipes.iter().chain(std::iter::once(&end)) {
        if p < pos || p > end {
            continue;
        }
        let raw = &line[pos..p];
        let lead = raw.len() - raw.trim_start().len();
        let at = index + raw[..lead].encode_utf16().count() as i32;
        cells.push(Cell {
            at,
            value: raw.trim().replace("\\|", "|"),
        });
        index += raw.encode_utf16().count() as i32 + 1;
        pos = p + 1;
    }
    if cells.is_empty() {
        return None;
    }
    let mut before = 0;
    let mut units = 0;
    for pipe in &mut pipes {
        units += line[before..*pipe].encode_utf16().count();
        before = *pipe;
        *pipe = units;
    }
    Some(Source {
        start,
        end: start + line.encode_utf16().count() as i32,
        cells,
        pipes,
    })
}

fn alignment(cell: &Cell) -> Option<Align> {
    let value = &cell.value;
    let mid = value.strip_prefix(':').unwrap_or(value);
    let mid = mid.strip_suffix(':').unwrap_or(mid);
    if mid.is_empty() || !mid.bytes().all(|b| b == b'-') {
        return None;
    }
    Some(if value.ends_with(':') {
        if value.starts_with(':') {
            Align::Center
        } else {
            Align::Right
        }
    } else {
        Align::Left
    })
}

pub fn parse(source: &str) -> Vec<Table> {
    let mut blocks = Vec::new();
    if !source.contains('|') {
        return blocks;
    }
    let mut lines = Vec::new();
    let mut offset = 0;
    let mut fences = Fences::default();
    for line in source.split('\n') {
        lines.push(if fences.line(line).is_some() {
            None
        } else {
            split(line, offset)
        });
        offset += line.encode_utf16().count() as i32 + 1;
    }
    let mut i = 0;
    while i + 1 < lines.len() {
        let (Some(header), Some(sep)) = (&lines[i], &lines[i + 1]) else {
            i += 1;
            continue;
        };
        let n = header.cells.len();
        if n != sep.cells.len() {
            i += 1;
            continue;
        }
        let Some(columns) = sep.cells.iter().map(alignment).collect::<Option<Vec<_>>>() else {
            i += 1;
            continue;
        };
        let mut rows = vec![lines[i].take().unwrap(), lines[i + 1].take().unwrap()];
        i += 2;
        while i < lines.len() && lines[i].as_ref().is_some_and(|r| r.cells.len() <= n) {
            rows.push(lines[i].take().unwrap());
            i += 1;
        }
        blocks.push(Table {
            columns,
            lines: rows,
        });
    }
    blocks
}
