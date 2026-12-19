//! Bounded, fixed-depth readers for WebM stickers and Matroska broadcasts.
//! Unknown elements are skipped without recursion or allocation.
//! https://www.matroska.org/technical/elements.html
use anyhow::{Context, Result, ensure};
pub(crate) const SEGMENT: u32 = 0x18538067;
pub(crate) const CLUSTER: u32 = 0x1f43b675;
pub(crate) struct Fields<'a>(pub(crate) &'a [u8]);
fn uint(bytes: &[u8]) -> Result<u64> {
    ensure!((1..=8).contains(&bytes.len()), "Некорректное число WebM");
    Ok(bytes.iter().fold(0, |n, b| (n << 8) | u64::from(*b)))
}
pub(crate) fn vint(input: &mut &[u8], id: bool) -> Result<(u64, bool)> {
    let first = *input.first().context("Не хватает данных WebM")?;
    let width = first.leading_zeros() as usize + 1;
    ensure!(width <= if id { 4 } else { 8 }, "Ошибка длины WebM");
    let (head, tail) = input
        .split_at_checked(width)
        .context("Оборванное поле WebM")?;
    *input = tail;
    let mask = (1u64 << (7 * width)) - 1;
    let v = uint(head)?;
    Ok(if id {
        (v, false)
    } else {
        (v & mask, v & mask == mask)
    })
}
impl<'a> Fields<'a> {
    pub(crate) fn pop(&mut self) -> Result<Option<(u32, &'a [u8])>> {
        if self.0.is_empty() {
            return Ok(None);
        }
        let id = vint(&mut self.0, true)?.0 as u32;
        let (n, unknown) = vint(&mut self.0, false)?;
        ensure!(
            !unknown || matches!(id, SEGMENT | CLUSTER),
            "Нет длины элемента WebM"
        );
        let n = if unknown {
            self.0.len()
        } else {
            usize::try_from(n)?
        };
        let (data, rest) = self
            .0
            .split_at_checked(n)
            .context("Элемент выходит за границу WebM")?;
        self.0 = rest;
        Ok(Some((id, data)))
    }
}
pub(crate) fn field(bytes: &[u8], key: u32) -> Result<Option<&[u8]>> {
    let mut fields = Fields(bytes);
    while let Some((id, body)) = fields.pop()? {
        if id == key {
            return Ok(Some(body));
        }
    }
    Ok(None)
}
pub(crate) fn required(bytes: &[u8], key: u32) -> Result<&[u8]> {
    field(bytes, key)?.context("Неполный файл WebM")
}
pub(crate) fn number(bytes: &[u8], key: u32, fallback: u64) -> Result<u64> {
    field(bytes, key)?.map_or(Ok(fallback), uint)
}
