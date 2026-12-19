//! Telegram hash ranges need not use the same boundaries as the network reads.
//! Check the stream incrementally and keep at most one page of expected hashes.
use super::*;
use sha2::{Digest, Sha256};
use std::collections::VecDeque;

#[derive(Clone)]
pub(super) struct RangeHash {
    pub offset: u64,
    pub bytes: u64,
    pub sha: [u8; 32],
}
#[derive(Clone, Default)]
pub(super) struct Proof {
    pub read: u64,
    verified: u64,
    expected: VecDeque<RangeHash>,
    digest: Sha256,
}
impl Proof {
    fn page(&mut self, mut page: Vec<RangeHash>, total: u64) -> Result<()> {
        ensure!(
            !page.is_empty(),
            "Telegram не вернул контрольную сумму файла"
        );
        page.sort_unstable_by_key(|h| h.offset);
        let mut cursor = self.verified;
        for h in page
            .into_iter()
            .filter(|h| h.offset >= self.verified)
            .take(256)
        {
            ensure!(
                h.offset == cursor && h.bytes > 0 && h.bytes <= 16 * 1024 * 1024,
                "Некорректный диапазон проверки файла"
            );
            cursor = cursor.saturating_add(h.bytes);
            self.expected.push_back(h);
            if cursor >= total {
                break;
            }
        }
        ensure!(
            !self.expected.is_empty(),
            "Нет контрольной суммы для принятой части файла"
        );
        Ok(())
    }
    pub(super) async fn check<R: Remote>(
        &mut self,
        remote: &R,
        item: &R::Item,
        total: u64,
        mut data: &[u8],
    ) -> Result<()> {
        ensure!(
            self.read.saturating_add(data.len() as u64) <= total,
            "Размер вложения изменился"
        );
        while !data.is_empty() {
            if self.expected.is_empty() {
                let page = remote.hashes(item, self.read).await?;
                self.page(page, total)?;
            }
            let h = self.expected.front().context("Пропущена проверка блока")?;
            let end = h.offset.saturating_add(h.bytes).min(total);
            ensure!(
                end > self.read && self.read >= h.offset,
                "Неверный диапазон контрольной суммы"
            );
            let n = data.len().min((end - self.read) as usize);
            self.digest.update(&data[..n]);
            data = &data[n..];
            self.read += n as u64;
            if self.read == end {
                let sum: [u8; 32] = self.digest.finalize_reset().into();
                ensure!(
                    sum == h.sha,
                    "Контрольная сумма вложения не совпала. Файл не сохранён"
                );
                self.verified = end;
                self.expected.pop_front();
            }
        }
        Ok(())
    }
    pub(super) fn complete(&self, total: u64) -> bool {
        self.verified == total && self.read == total && total > 0
    }
}
