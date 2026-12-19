use super::*;
use crate::{stream::fixture, video::round::DEMO};
use std::io::Cursor;

// Reposition the actual movie index after the last sample. Shift all track
// pointers to match the new file and leave encoded H.264/AAC bytes unchanged.
fn tail_index() -> Vec<u8> {
    let list = top(&mut Cursor::new(DEMO), DEMO.len()).unwrap();
    let movie = one(&list, b"moov").unwrap();
    let media = one(&list, b"mdat").unwrap();
    assert_eq!(movie.end, media.start);
    let mut tail = DEMO[movie.start..movie.end].to_vec();
    let tracks: Vec<_> = tail
        .windows(4)
        .enumerate()
        .filter_map(|(i, b)| (b == b"stco").then_some(i))
        .collect();
    assert_eq!(tracks.len(), 2);
    let shift = tail.len() as u32;
    for at in tracks {
        for n in 0..be32(&tail, at + 8).unwrap() {
            let i = at + 12 + n * 4;
            let off = be32(&tail, i).unwrap() as u32 - shift;
            tail[i..i + 4].copy_from_slice(&off.to_be_bytes());
        }
    }
    [&DEMO[..movie.start], &DEMO[media.start..], &tail].concat()
}

fn index(data: &[u8]) -> Option<View> {
    plan(&mut Cursor::new(data), data.len() as u64)
}

#[test]
fn tail_index_preserves_samples_and_new_cursors_share_immutable_view() {
    let input = tail_index();
    let (video, _feed) = fixture(&input);
    assert!(index(DEMO).is_none());
    let mut a = video.cursor().prepare().unwrap();
    let view = a.view.clone().unwrap();
    let head = view.header.len();
    let first = DEMO.windows(4).position(|b| b == b"stco").unwrap();
    let start = be32(DEMO, first + 12).unwrap();
    assert_eq!(view.spans.len(), 1);
    assert_eq!(view.size as usize - head, DEMO.len() - start);
    assert!(view.resolve(head as u64 - 1).is_none() && view.resolve(view.size).is_none());
    let mut out = vec![];
    a.read_to_end(&mut out).unwrap();
    assert_eq!(&out[head..], &DEMO[start..]);
    assert_eq!(out.len() as u64, view.size);
    assert!(index(&out).is_none());
    let mut b = video.cursor();
    assert!(std::sync::Arc::ptr_eq(b.view.as_ref().unwrap(), &view));
    for x in [head - 3, head, head + 77, out.len() - 32] {
        b.seek(SeekFrom::Start(x as u64)).unwrap();
        let mut sample = [0; 32];
        b.read_exact(&mut sample).unwrap();
        assert_eq!(sample, out[x..x + 32]);
    }
    b.seek(SeekFrom::End(-3)).unwrap();
    let mut bytes = [0; 10];
    assert_eq!(b.read(&mut bytes).unwrap(), 3);
}

#[test]
fn unsupported_or_inconsistent_indexes_use_the_original_stream() {
    let input = tail_index();
    for (key, offset, value) in [
        (b"stco", 8, u32::MAX),
        (b"stco", 12, 1),
        (b"stco", 12, u32::MAX),
        (b"stsc", 12, 2),
        (b"stsc", 16, 0),
        (b"stsc", 20, 2),
        (b"stsz", 12, u32::MAX),
        (b"stsz", 8, u32::MAX),
        (b"url ", 4, 0),
        (b"stsd", 8, 0),
        (b"moov", 0, u32::from_be_bytes(*b"moof")),
    ] {
        let at = input.windows(4).position(|b| b == key).unwrap() + offset;
        let mut corrupted = input.clone();
        corrupted[at..at + 4].copy_from_slice(&value.to_be_bytes());
        assert!(index(&corrupted).is_none(), "{key:?} {offset}");
    }
    let mut overlap = input.clone();
    let at = overlap.windows(4).position(|b| b == b"stco").unwrap() + 12;
    overlap.copy_within(at..at + 4, at + 4);
    assert!(index(&overlap).is_none());
    for cut in [0, 7, 8, 16, 23, 42, 63, input.len() - 5, input.len() - 1] {
        assert!(index(&input[..cut]).is_none());
    }
    let (video, _feed) = fixture(&overlap);
    let mut cursor = video.cursor().prepare().unwrap();
    assert_eq!(cursor.len(), overlap.len() as u64);
    let mut original = vec![];
    cursor.read_to_end(&mut original).unwrap();
    assert_eq!(original, overlap);
}

#[test]
fn wide_offsets_fixed_size_and_extended_lengths_are_validated() {
    let mut list = vec![];
    let mut bytes = Vec::new();
    fn wrapped(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
        [
            ((8 + data.len()) as u32).to_be_bytes().as_slice(),
            name,
            data,
        ]
        .concat()
    }
    let reference = wrapped(
        b"dinf",
        &wrapped(b"dref", b"\0\0\0\0\0\0\0\x01\0\0\0\x0curl \0\0\0\x01"),
    );
    let desc = wrapped(
        b"stsd",
        b"\0\0\0\0\0\0\0\x01\0\0\0\x10avc1\0\0\0\0\0\0\0\x01",
    );
    let run = wrapped(b"stsc", &[0u32, 1, 1, 2, 1].map(u32::to_be_bytes).concat());
    let sizes = wrapped(b"stsz", &[0u32, 512, 4].map(u32::to_be_bytes).concat());
    let first = 1u64 << 32;
    let offsets = wrapped(
        b"co64",
        &[2, first, first + 4096].map(u64::to_be_bytes).concat(),
    );
    let table = wrapped(b"stbl", &[desc, run, sizes, offsets].concat());
    bytes.extend(wrapped(
        b"trak",
        &wrapped(b"mdia", &wrapped(b"minf", &[reference, table].concat())),
    ));
    let root = atom(&bytes, 0, bytes.len()).unwrap();
    track(&bytes, root, &mut list).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(
        (list[1].physical, list[1].len, list[1].wide),
        (first + 4096, 1024, true)
    );
    let big = [b"\0\0\0\x01mdat".as_slice(), &u64::MAX.to_be_bytes()].concat();
    assert!(atom(&big, 1, 100).is_none());
}
