//! Relocate the small index of a locally generated, non-fragmented MP4.
//! We only accept this writer's exact tree. No change is made if the layout
//! differs. The rest of the file is moved once, without a second MP4 buffer.
use std::ops::Range;
struct BoxRef {
    key: [u8; 4],
    area: Range<usize>,
}
fn children(data: &[u8], mut r: Range<usize>) -> Option<Vec<BoxRef>> {
    let mut list = vec![];
    while !r.is_empty() {
        if r.len() < 8 || list.len() >= 128 {
            return None;
        }
        let i = r.start;
        let size = u32::from_be_bytes(data[i..i + 4].try_into().ok()?) as usize;
        if size < 8 || size > r.len() {
            return None;
        }
        list.push(BoxRef {
            key: data[i + 4..i + 8].try_into().ok()?,
            area: i..i + size,
        });
        r.start += size;
    }
    Some(list)
}
fn descend(data: &[u8], area: &Range<usize>, tag: &[u8; 4]) -> Option<Range<usize>> {
    let mut out = None;
    for elem in children(data, area.start + 8..area.end)? {
        if elem.key == *tag {
            if out.is_some() {
                return None;
            }
            out = Some(elem.area);
        }
    }
    out
}
fn shift(table: &mut [u8], width: usize, start: usize, end: usize, amount: usize) -> Option<()> {
    let count = u32::from_be_bytes(table.get(4..8)?.try_into().ok()?) as usize;
    if count == 0 || count.checked_mul(width)? != table.len() - 8 {
        return None;
    }
    for chunk in table[8..].chunks_exact_mut(width) {
        let mut n = 0u64;
        for b in chunk.iter() {
            n = (n << 8) | u64::from(*b);
        }
        if !(start as u64..end as u64).contains(&n) {
            return None;
        }
        let new = n.checked_add(amount as u64)?;
        if width == 4 && new > u32::MAX as u64 {
            return None;
        }
        chunk.copy_from_slice(&new.to_be_bytes()[8 - width..]);
    }
    Some(())
}
pub(super) fn front(data: &mut [u8], sound: bool) -> Option<()> {
    let boxes = children(data, 0..data.len())?;
    let [prefix @ .., mdat, moov] = boxes.as_slice() else {
        return None;
    };
    if mdat.key != *b"mdat"
        || moov.key != *b"moov"
        || prefix.first()?.key != *b"ftyp"
        || !prefix
            .iter()
            .all(|b| matches!(&b.key, b"ftyp" | b"free" | b"uuid"))
    {
        return None;
    }
    let mut index = data[moov.area.clone()].to_vec();
    let size = index.len();
    let mut tracks = 0;
    for child in children(&index, 8..size)? {
        if child.key == *b"mvex" {
            return None;
        }
        if child.key != *b"trak" {
            continue;
        }
        let mdia = descend(&index, &child.area, b"mdia")?;
        let minf = descend(&index, &mdia, b"minf")?;
        let stbl = descend(&index, &minf, b"stbl")?;
        let mut found = false;
        for b in children(&index, stbl.start + 8..stbl.end)? {
            let width = match &b.key {
                b"stco" => 4,
                b"co64" => 8,
                b"saio" => return None,
                _ => continue,
            };
            if found {
                return None;
            }
            found = true;
            shift(
                &mut index[b.area.start + 8..b.area.end],
                width,
                mdat.area.start + 8,
                mdat.area.end,
                size,
            )?;
        }
        if !found {
            return None;
        }
        tracks += 1;
    }
    if tracks != 1 + usize::from(sound) {
        return None;
    }
    data.copy_within(mdat.area.clone(), mdat.area.start + size);
    data[mdat.area.start..mdat.area.start + size].copy_from_slice(&index);
    // Remove the optional Windows encoder version marker from our own notes.
    for part in prefix.iter().filter(|b| b.key == *b"uuid") {
        data[part.area.start + 4..part.area.start + 8].copy_from_slice(b"free");
        data[part.area.start + 8..part.area.end].fill(0);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offsets_must_point_into_payload_and_unsupported_layout_is_untouched() {
        for width in [4, 8] {
            let mut bytes = vec![0, 0, 0, 0, 0, 0, 0, 2];
            for n in [18u64, 23] {
                bytes.extend_from_slice(&n.to_be_bytes()[8 - width..]);
            }
            shift(&mut bytes, width, 18, 24, 250).unwrap();
            assert_eq!(&bytes[8..8 + width], &268u64.to_be_bytes()[8 - width..]);
            assert_eq!(&bytes[8 + width..], &273u64.to_be_bytes()[8 - width..]);
            assert!(shift(&mut bytes, width, 18, 24, 250).is_none());
        }
        let mut data = b"\0\0\0\x08ftyp\0\0\0\x10mdat12345678\0\0\0\x08moov".to_vec();
        let original = data.clone();
        assert!(front(&mut data, true).is_none());
        assert_eq!(data, original);
    }
}
