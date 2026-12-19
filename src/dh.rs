//! Shared validation for Telegram's public DH groups in SRP and calls.
use anyhow::{Result, ensure};
use crypto_bigint::U2048;

// Telegram's public, previously verified 2048-bit safe prime. Only the
// generator values with the required residue are allowed by this fast path.
pub(crate) const TELEGRAM: U2048 = U2048::from_be_hex(concat!(
    "C71CAEB9C6B1C9048E6C522F70F13F73980D40238E3E21C14934D037563D930F",
    "48198A0AA7C14058229493D22530F4DBFA336F6E0AC925139543AED44CCE7C37",
    "20FD51F69458705AC68CD4FE6B6B13ABDC9746512969328454F18FAF8C595F64",
    "2477FE96BB2A941D5BCD1D4AC8CC49880708FA9B378E3C4F3A9060BEE67CF9A4",
    "A4A695811051907E162753B56B0F6B410DBA74D8A84B2A14B3144E0EF1284754",
    "FD17ED950D5965B4B9DD46582DB1178D169C6BC465B0D6FF9CA3928FEF5B9AE4",
    "E418FC15E83EBEA0F87FA9FF5EED70050DED2849F47BF959D956850CE929851F",
    "0D8115F635B105EE2E4E15D04B2454BF6F4FADF034B10403119CD8E3B92FCC5B",
));

pub(crate) fn check_group(p: &[u8], g: i32) -> Result<U2048> {
    ensure!(
        p.len() == 256 && p[0] & 128 != 0 && p[255] & 1 != 0 && (2..=7).contains(&g),
        "Неверные параметры шифрования"
    );
    let prime = U2048::from_be_slice(p);
    if prime == TELEGRAM {
        ensure!(matches!(g, 3 | 4 | 5 | 7), "Неверный генератор группы");
    } else {
        let n = num_bigint::BigUint::from_bytes_be(p);
        ensure!(
            grammers_crypto::check_dh_prime(&n, g).unwrap_or(false),
            "Параметры шифрования не прошли проверку"
        );
    }
    Ok(prime)
}
