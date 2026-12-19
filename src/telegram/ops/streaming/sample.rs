//! Sparse replay of our bundled MP4. Chunk offsets point into distant
//! sections of mdat. The extra padding only exists when a decoder asks for it.
use super::*;
use crate::video::round::DEMO;
pub(crate) mod long;
pub(crate) const ID: i64 = -820012;
const GAP: usize = 16 * 1024 * 1024;
pub(crate) const SIZE: usize = DEMO.len() + 9 * GAP;

pub(super) struct Sample {
    header: Vec<u8>,
    spans: Vec<(usize, usize, usize)>,
    pub(super) delay: Duration,
}
fn number(src: &[u8], at: usize) -> Result<usize> {
    Ok(u32::from_be_bytes(src.get(at..at + 4).context("Нет данных")?.try_into()?) as usize)
}
impl Sample {
    pub(super) fn new() -> Result<Self> {
        let payload = DEMO
            .windows(4)
            .position(|v| v == b"mdat")
            .context("Нет mdat")?
            + 4;
        ensure!(
            payload >= 8 && payload < DEMO.len(),
            "Неверная разметка MP4"
        );
        let mut header = DEMO[..payload].to_vec();
        let len = u32::try_from(SIZE - (payload - 8))?;
        header[payload - 8..payload - 4].copy_from_slice(&len.to_be_bytes());
        let mut chunks = vec![];
        for (ix, _) in DEMO[..payload]
            .windows(4)
            .enumerate()
            .filter(|(_, b)| *b == b"stco")
        {
            let n = number(DEMO, ix + 8)?;
            ensure!(
                n == 10 && ix + 12 + n * 4 <= payload,
                "Изменилась структура образца"
            );
            for i in 0..n {
                let pos = ix + 12 + i * 4;
                let at = number(DEMO, pos)?;
                ensure!(
                    at >= payload && at < DEMO.len(),
                    "Неверное расположение кадра"
                );
                chunks.push((at, i));
                header[pos..pos + 4].copy_from_slice(&u32::try_from(at + i * GAP)?.to_be_bytes());
            }
        }
        ensure!(chunks.len() == 20, "Демо требует две дорожки");
        chunks.sort_unstable();
        chunks.push((DEMO.len(), 10));
        let mut spans = Vec::new();
        for pair in chunks.windows(2) {
            let (at, i) = pair[0];
            ensure!(
                pair[1].1 >= i && pair[1].0 > at,
                "Неожиданный порядок фрагментов"
            );
            spans.push((at + i * GAP, at, pair[1].0 - at))
        }
        Ok(Self {
            header,
            spans,
            delay: Duration::from_millis(42),
        })
    }
}
impl Fetch for Sample {
    async fn load(&self, index: u32) -> Result<Vec<u8>> {
        if !self.delay.is_zero() {
            tokio::time::sleep(self.delay).await
        }
        let from = index as usize * BLOCK as usize;
        ensure!(from < SIZE, "Фрагмент за пределами образца");
        let to = SIZE.min(from + BLOCK as usize);
        let mut out = vec![0; to - from];
        if index == 0 {
            out[..self.header.len()].copy_from_slice(&self.header)
        }
        for &(start, original, len) in &self.spans {
            let left = from.max(start);
            let right = to.min(start + len);
            if left < right {
                let offset = original + left - start;
                out[left - from..right - from]
                    .copy_from_slice(&DEMO[offset..offset + (right - left)]);
            }
        }
        Ok(out)
    }
}
pub(crate) fn play() -> Result<Stream> {
    run(ID, SIZE, Sample::new()?)
}
fn run(id: i64, size: usize, sample: impl Fetch) -> Result<Stream> {
    let (stream, feed) = Stream::pair(id, size as u64)?;
    let sample = Arc::new(sample);
    std::thread::Builder::new()
        .name("ayu-demo-stream".into())
        .spawn(move || {
            if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
            {
                rt.block_on(drive(sample, feed));
            }
        })?;
    Ok(stream)
}
