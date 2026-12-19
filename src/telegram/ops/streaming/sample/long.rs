//! Long-form, contiguous demo without shipping a second video. Repeat the
//! encoded slots in our specific flight.mp4, including its two keyframes,
//! and index all samples at the end of the virtual file. No external input.
use super::*;
use std::sync::OnceLock;

pub(crate) const ID: i64 = -840092;
const REPEAT: usize = 300;
pub(crate) const MILLIS: u32 = 3008 * REPEAT as u32;
const ORIGINAL: usize = 2360;
const DATA: usize = DEMO.len() - ORIGINAL;
const START: usize = 32;
const TAIL: usize = START + REPEAT * DATA;
const EXTRA: usize = 12 * (9 + 2) + 4 * (90 + 141 + 10 + 10 + 2);
pub(crate) const SIZE: usize = TAIL + 2281 + (REPEAT - 1) * EXTRA;

struct Dense(OnceLock<Vec<u8>>);

fn put(buf: &mut [u8], at: usize, value: usize) {
    buf[at..at + 4].copy_from_slice(&(value as u32).to_be_bytes());
}
fn get(buf: &[u8], at: usize) -> usize {
    u32::from_be_bytes(buf[at..at + 4].try_into().unwrap()) as usize
}

fn repeat_table(b: &[u8], to: &mut Vec<u8>, key: &[u8; 4]) {
    let head = if key == b"stsz" { 12 } else { 8 };
    let count = get(b, head - 4);
    let stride = if key == b"stsc" { 12 } else { 4 };
    let base = to.len();
    to.extend_from_slice(&b[..head]);
    put(to, base + head - 4, count * REPEAT);
    for cycle in 0..REPEAT {
        for row in b[head..].chunks_exact(stride) {
            let first = get(row, 0);
            let value = match key {
                b"stco" => first - ORIGINAL + START + cycle * DATA,
                b"stsc" => first + 10 * cycle,
                b"stss" => first + 90 * cycle,
                _ => first,
            };
            to.extend_from_slice(&(value as u32).to_be_bytes());
            to.extend_from_slice(&row[4..]);
        }
    }
}

fn boxes(mut source: &[u8], out: &mut Vec<u8>) {
    while !source.is_empty() {
        let n = get(source, 0);
        let key: &[u8; 4] = source[4..8].try_into().unwrap();
        let body = &source[8..n];
        let base = out.len();
        out.extend_from_slice(&source[..8]);
        match key {
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" => boxes(body, out),
            b"stsz" | b"stsc" | b"stco" | b"stss" => repeat_table(body, out, key),
            _ => {
                let start = out.len();
                out.extend_from_slice(body);
                let b = &mut out[start..];
                match key {
                    b"mvhd" => put(b, 16, 144384 * REPEAT),
                    b"tkhd" => put(b, 20, 144384 * REPEAT),
                    b"mdhd" if get(b, 12) == 30_000 => {
                        // 90 video frames must cover exactly 141 AAC packets.
                        put(b, 12, 90_000);
                        put(b, 16, 90 * 3008 * REPEAT);
                    }
                    b"mdhd" => put(b, 16, 144384 * REPEAT),
                    b"stts" | b"ctts" => {
                        let count = get(b, 8);
                        if count == 90 {
                            put(b, 12, 3008)
                        }
                        put(b, 8, count * REPEAT);
                    }
                    _ => {}
                }
            }
        }
        let len = out.len() - base;
        put(out, base, len);
        source = &source[n..];
    }
}
fn index() -> Vec<u8> {
    let mut moov = Vec::with_capacity(SIZE - TAIL);
    boxes(&DEMO[63..2344], &mut moov);
    assert_eq!(moov.len(), SIZE - TAIL);
    moov
}
impl Fetch for Dense {
    async fn load(&self, index_no: u32) -> Result<Vec<u8>> {
        tokio::time::sleep(Duration::from_millis(22)).await;
        let mut at = index_no as usize * BLOCK as usize;
        ensure!(at < SIZE, "За пределами видео");
        let end = SIZE.min(at + BLOCK as usize);
        let mut data = Vec::with_capacity(end - at);
        if at == 0 {
            data.extend_from_slice(&DEMO[..24]);
            data.extend_from_slice(&((TAIL - 24) as u32).to_be_bytes());
            data.extend_from_slice(b"mdat");
            at = START;
        }
        while at < end && at < TAIL {
            let offset = (at - START) % DATA;
            let n = (end - at).min(DATA - offset);
            data.extend_from_slice(&DEMO[ORIGINAL + offset..ORIGINAL + offset + n]);
            at += n;
        }
        if at < end {
            data.extend_from_slice(&self.0.get_or_init(index)[at - TAIL..end - TAIL]);
        }
        Ok(data)
    }
}
pub(crate) fn play() -> Result<Stream> {
    run(ID, SIZE, Dense(OnceLock::new()))
}

#[cfg(test)]
#[test]
fn contiguous_demo_index_and_virtual_payload_stay_in_sync() {
    let meta = index();
    assert_eq!(get(&meta, 0), SIZE - TAIL);
    assert_eq!(&meta[4..8], b"moov");
    assert_eq!(get(DEMO, 0), 24);
    assert_eq!(&DEMO[2348..2352], b"mdat");
    assert_eq!(get(DEMO, 2344), DATA + 16);
    let stco = DEMO.windows(4).position(|b| b == b"stco").unwrap();
    assert_eq!(get(DEMO, stco + 12), ORIGINAL);
    assert!(meta.len() + TAIL > 128 * 1024 * 1024);
}
