//! A virtual fast-start view for conventional, self-contained MP4 files.
//! Sample bytes, sample order, sizes, timestamps and edit lists stay untouched.
//! Only the header and chunk offsets are rebuilt. Unsupported layouts use the
//! original seekable source, including fragmented movies and multiple mdats.
use std::{
    io::{Read, Seek, SeekFrom},
    ops::Range,
};
use zeroize::Zeroizing;
const MAX_INDEX: usize = 8 * 1024 * 1024;
const MAX_CHUNKS: usize = 250_000;
const MIN_GAP: u64 = 64 * 1024;

pub(super) struct View {
    pub header: Zeroizing<Vec<u8>>,
    spans: Vec<Span>,
    pub size: u64,
}
struct Span {
    logical: u64,
    original: u64,
    len: u64,
}
impl View {
    pub fn resolve(&self, offset: u64) -> Option<(u64, u64)> {
        let i = self
            .spans
            .partition_point(|v| v.logical <= offset)
            .checked_sub(1)?;
        let span = self.spans.get(i)?;
        let skip = offset - span.logical;
        (skip < span.len).then(|| (span.original + skip, span.original + span.len))
    }
}

#[derive(Clone, Copy)]
struct Atom {
    key: [u8; 4],
    start: usize,
    body: usize,
    end: usize,
}
fn be32(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}
fn be64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(
        bytes.get(at..at.checked_add(8)?)?.try_into().ok()?,
    ))
}
fn atom(head: &[u8], start: usize, end: usize) -> Option<Atom> {
    let key = head.get(4..8)?.try_into().ok()?;
    let (n, k) = match be32(head, 0)? {
        0 => (end.checked_sub(start)?, 8),
        1 => (usize::try_from(be64(head, 8)?).ok()?, 16),
        v => (v, 8),
    };
    let next = start.checked_add(n)?;
    if n < k || next > end {
        return None;
    }
    Some(Atom {
        key,
        start,
        body: start + k,
        end: next,
    })
}
fn children(data: &[u8], parent: Atom) -> Option<Vec<Atom>> {
    let mut at = parent.body;
    let mut items = Vec::new();
    while at < parent.end {
        if items.len() >= 512 {
            return None;
        }
        let child = atom(data.get(at..parent.end)?, at, parent.end)?;
        items.push(child);
        at = child.end
    }
    Some(items)
}
fn one(list: &[Atom], key: &[u8; 4]) -> Option<Atom> {
    let mut matches = list.iter().filter(|item| &item.key == key);
    let item = *matches.next()?;
    matches.next().is_none().then_some(item)
}
struct Chunk {
    physical: u64,
    len: u64,
    field: usize,
    wide: bool,
}
fn track(buf: &[u8], track: Atom, out: &mut Vec<Chunk>) -> Option<()> {
    let mdia = one(&children(buf, track)?, b"mdia")?;
    let minf = one(&children(buf, mdia)?, b"minf")?;
    let info = children(buf, minf)?;
    let dinf = one(&info, b"dinf")?;
    let dref = one(&children(buf, dinf)?, b"dref")?;
    // Only move chunks for local, self-contained streams.
    if dref.end - dref.body != 20
        || be32(buf, dref.body)? != 0
        || be32(buf, dref.body + 4)? != 1
        || &buf[dref.body + 8..dref.end] != b"\0\0\0\x0curl \0\0\0\x01"
    {
        return None;
    }
    let table = one(&info, b"stbl")?;
    let boxes = children(buf, table)?;
    let descriptions = one(&boxes, b"stsd")?;
    if be32(buf, descriptions.body)? != 0 || be32(buf, descriptions.body + 4)? != 1 {
        return None;
    }
    let begin = descriptions.body + 8;
    let entry = atom(buf.get(begin..descriptions.end)?, begin, descriptions.end)?;
    if entry.end != descriptions.end
        || entry.end - entry.body < 8
        || &buf[entry.body + 6..entry.body + 8] != b"\0\x01"
        || matches!(&entry.key, b"encv" | b"enca")
    {
        return None;
    }
    if boxes
        .iter()
        .any(|x| matches!(&x.key, b"saio" | b"saiz" | b"senc" | b"stz2"))
    {
        return None;
    }
    let sizes = one(&boxes, b"stsz")?;
    let runs = one(&boxes, b"stsc")?;
    let mut offset_tables = boxes.iter().filter(|a| matches!(&a.key, b"stco" | b"co64"));
    let offsets = *offset_tables.next()?;
    if offset_tables.next().is_some()
        || [offsets, sizes, runs]
            .iter()
            .any(|a| be32(buf, a.body) != Some(0))
    {
        return None;
    }
    let wide = &offsets.key == b"co64";
    let stride = if wide { 8 } else { 4 };
    let count = be32(buf, offsets.body + 4)?;
    let n = be32(buf, runs.body + 4)?;
    let fixed = be32(buf, sizes.body + 4)?;
    let samples = be32(buf, sizes.body + 8)?;
    if count > MAX_CHUNKS.saturating_sub(out.len())
        || samples > 16_000_000
        || n > count
        || n == 0
        || offsets.body + 8 + count * stride != offsets.end
        || runs.body + 8 + n * 12 != runs.end
        || sizes.body + 12 + if fixed == 0 { 4 * samples } else { 0 } != sizes.end
    {
        return None;
    }
    let mut sample = 0usize;
    let mut index = 1;
    for r in 0..n {
        let run = runs.body + 8 + r * 12;
        let start = be32(buf, run)?;
        let per = be32(buf, run + 4)?;
        let description = be32(buf, run + 8)?;
        let end = if r + 1 == n {
            count + 1
        } else {
            be32(buf, run + 12)?
        };
        if description != 1 || start != index || end <= start || end > count + 1 || per == 0 {
            return None;
        }
        while index < end {
            let stop = sample.checked_add(per)?;
            if stop > samples {
                return None;
            }
            let field = offsets.body + 8 + (index - 1) * stride;
            let physical = if wide {
                be64(buf, field)?
            } else {
                be32(buf, field)? as u64
            };
            let mut len = fixed as u64 * per as u64;
            if fixed == 0 {
                for i in sample..stop {
                    len = len.checked_add(be32(buf, sizes.body + 12 + i * 4)? as u64)?
                }
            }
            if len == 0 {
                return None;
            }
            out.push(Chunk {
                physical,
                len,
                field,
                wide,
            });
            sample = stop;
            index += 1;
        }
    }
    (sample == samples).then_some(())
}

fn read_at(file: &mut (impl Read + Seek), r: Range<usize>, dst: &mut Vec<u8>) -> Option<()> {
    let start = dst.len();
    let size = start.checked_add(r.len())?;
    if size > MAX_INDEX {
        return None;
    }
    file.seek(SeekFrom::Start(r.start as u64)).ok()?;
    dst.resize(size, 0);
    file.read_exact(&mut dst[start..]).ok()
}
fn top(file: &mut (impl Read + Seek), len: usize) -> Option<Vec<Atom>> {
    let mut at = 0usize;
    let mut list = Vec::new();
    while at < len {
        if list.len() >= 32 {
            return None;
        }
        let mut head = [0; 16];
        let bytes = (len - at).min(16);
        file.seek(SeekFrom::Start(at as u64)).ok()?;
        file.read_exact(&mut head[..bytes]).ok()?;
        let next = atom(&head[..bytes], at, len)?;
        if !matches!(
            &next.key,
            b"ftyp" | b"mdat" | b"moov" | b"wide" | b"free" | b"skip"
        ) {
            return None;
        }
        list.push(next);
        at = next.end;
    }
    Some(list)
}

pub(super) fn plan(file: &mut (impl Read + Seek), length: u64) -> Option<View> {
    let list = top(file, usize::try_from(length).ok()?)?;
    let kind = one(&list, b"ftyp")?;
    let movie = one(&list, b"moov")?;
    let media = one(&list, b"mdat")?;
    if kind.start != 0 || movie.start == 0 || media.start == 0 {
        return None;
    }
    let header_size = kind
        .end
        .checked_add(movie.end - movie.start)?
        .checked_add(16)?;
    if header_size > MAX_INDEX {
        return None;
    }
    let mut header = Zeroizing::new(Vec::with_capacity(header_size));
    read_at(file, kind.start..kind.end, &mut header)?;
    read_at(file, movie.start..movie.end, &mut header)?;
    if be32(&header, kind.end)? == 0 {
        return None;
    }
    let root = atom(&header[kind.end..], kind.end, header.len())?;
    let boxes = children(&header, root)?;
    if boxes
        .iter()
        .any(|a| matches!(&a.key, b"mvex" | b"cmov" | b"pssh" | b"meta"))
    {
        return None;
    }
    let mut chunks = vec![];
    for a in boxes.iter().filter(|v| &v.key == b"trak") {
        track(&header, *a, &mut chunks)?
    }
    if chunks.is_empty() {
        return None;
    }
    chunks.sort_unstable_by_key(|c| c.physical);
    let mdat = header.len();
    header.extend_from_slice(&[0, 0, 0, 1, b'm', b'd', b'a', b't', 0, 0, 0, 0, 0, 0, 0, 0]);
    let mut pos = header.len() as u64;
    let mut previous = media.body as u64;
    let mut spans: Vec<Span> = vec![];
    for chunk in chunks {
        let gap = chunk.physical.checked_sub(previous)?;
        let end = chunk.physical.checked_add(chunk.len)?;
        if end > media.end as u64 {
            return None;
        }
        if gap < MIN_GAP
            && let Some(last) = spans.last_mut()
        {
            last.len += gap + chunk.len;
            pos += gap;
        } else {
            spans.push(Span {
                logical: pos,
                original: chunk.physical,
                len: chunk.len,
            });
        }
        if chunk.wide {
            header[chunk.field..chunk.field + 8].copy_from_slice(&pos.to_be_bytes())
        } else {
            header[chunk.field..chunk.field + 4]
                .copy_from_slice(&u32::try_from(pos).ok()?.to_be_bytes())
        }
        pos += chunk.len;
        previous = end;
    }
    if movie.start < media.start && length.saturating_sub(pos) < MIN_GAP {
        return None;
    }
    header[mdat + 8..mdat + 16].copy_from_slice(&(pos - mdat as u64).to_be_bytes());
    Some(View {
        header,
        spans,
        size: pos,
    })
}

#[cfg(test)]
mod tests;
