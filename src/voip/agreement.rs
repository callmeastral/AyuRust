//! One-time Telegram call key agreement.
//! https://core.telegram.org/api/end-to-end/video-calls
use anyhow::{Context, Result, bail, ensure};
use crypto_bigint::{
    Odd, U2048,
    modular::{FixedMontyForm, FixedMontyParams},
};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use zeroize::{Zeroize, Zeroizing};

#[cfg(test)]
use crate::dh::TELEGRAM;
use crate::dh::check_group;

const EDGE: U2048 = U2048::ONE.shl_vartime(2048 - 64);
fn in_bounds(p: &U2048, v: &U2048) -> bool {
    v > &EDGE && *v < p.wrapping_sub(&EDGE)
}
fn encode(value: &U2048) -> [u8; 256] {
    let mut bytes = [0; 256];
    bytes.copy_from_slice(&value.to_be_bytes());
    bytes
}
fn power(base: &U2048, secret: &U2048, p: &U2048) -> U2048 {
    let params = FixedMontyParams::new_vartime(Odd::new(*p).expect("validated odd modulus"));
    let mut computed = FixedMontyForm::new(base, &params).pow(secret);
    let out = computed.retrieve();
    computed.zeroize();
    out
}

pub(super) struct Exchange {
    prime: U2048,
    private: Zeroizing<U2048>,
    public: [u8; 256],
}
pub(super) struct Shared {
    pub key: Zeroizing<[u8; 256]>,
    pub check: [u8; 32],
    pub fingerprint: i64,
}
impl Exchange {
    pub fn generate(p: &[u8], g: i32, random: &[u8]) -> Result<Self> {
        let prime = check_group(p, g)?;
        ensure!(random.len() == 256, "Недостаточно данных для звонка");
        let mut bytes = Zeroizing::new([0u8; 256]);
        for _ in 0..96 {
            getrandom::fill(bytes.as_mut_slice())
                .ok()
                .context("Недоступен системный генератор")?;
            for (b, server) in bytes.iter_mut().zip(random) {
                *b ^= *server
            }
            let private = Zeroizing::new(U2048::from_be_slice(bytes.as_slice()));
            if *private <= U2048::ONE || *private >= prime.wrapping_sub(&U2048::ONE) {
                continue;
            }
            let v = power(&U2048::from_u32(g as u32), &private, &prime);
            if in_bounds(&prime, &v) {
                return Ok(Self {
                    prime,
                    private,
                    public: encode(&v),
                });
            }
        }
        bail!("Не удалось подготовить ключ звонка")
    }
    pub fn public(&self) -> [u8; 256] {
        self.public
    }
    pub fn commitment(&self) -> [u8; 32] {
        Sha256::digest(self.public).into()
    }
    fn finish(self, remote: &[u8], caller: bool) -> Result<Shared> {
        ensure!(
            !remote.is_empty() && remote.len() <= 256,
            "Некорректная длина ключа"
        );
        let mut buf = [0; 256];
        buf[256 - remote.len()..].copy_from_slice(remote);
        let peer = U2048::from_be_slice(&buf);
        ensure!(
            in_bounds(&self.prime, &peer) && self.public != buf,
            "Ключ звонка вне допустимого диапазона"
        );
        let value = Zeroizing::new(power(&peer, &self.private, &self.prime));
        let key = Zeroizing::new(encode(&value));
        let digest = Sha1::digest(key.as_slice());
        let fingerprint = i64::from_le_bytes(digest[12..].try_into().unwrap());
        let caller_value = if caller {
            self.public.as_slice()
        } else {
            remote
        };
        let check = Sha256::new()
            .chain_update(key.as_slice())
            .chain_update(caller_value)
            .finalize()
            .into();
        Ok(Shared {
            key,
            fingerprint,
            check,
        })
    }
    pub fn finish_outgoing(self, remote: &[u8]) -> Result<Shared> {
        self.finish(remote, true)
    }
    pub fn finish_incoming(
        self,
        remote: &[u8],
        commitment: &[u8],
        fingerprint: i64,
    ) -> Result<Shared> {
        ensure!(
            remote.len() <= 256
                && commitment.len() == 32
                && bool::from(Sha256::digest(remote).as_slice().ct_eq(commitment)),
            "Не совпало подтверждение ключа звонка"
        );
        let shared = self.finish(remote, false)?;
        ensure!(
            bool::from(shared.fingerprint.ct_eq(&fingerprint)),
            "Не совпали отпечатки звонка"
        );
        Ok(shared)
    }
}

#[cfg(test)]
pub(super) fn test_exchange() -> Exchange {
    Exchange::generate(&encode(&TELEGRAM), 3, &[33u8; 256]).unwrap()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn voice_two_parties_derive_matching_keys_with_separate_private_material() {
        let a = test_exchange();
        let b = test_exchange();
        let (public, commitment) = (a.public(), a.commitment());
        assert_ne!(public, b.public());
        let key = a.finish_outgoing(&b.public()).unwrap();
        let other = b
            .finish_incoming(&public, &commitment, key.fingerprint)
            .unwrap();
        assert!(bool::from(key.key.as_slice().ct_eq(other.key.as_slice())));
        assert_eq!(key.check, other.check);
    }
    #[test]
    fn voice_exchange_rejects_invalid_group_and_substituted_parameters() {
        assert!(check_group(&[0; 256], 3).is_err());
        assert!(check_group(&encode(&TELEGRAM), 2).is_err());
        assert!(check_group(&encode(&TELEGRAM), 7).is_ok());
        assert!(test_exchange().finish_outgoing(&[1]).is_err());
        let a = test_exchange();
        let public = a.public();
        assert!(a.finish_outgoing(&public).is_err());
        let a = test_exchange();
        let b = test_exchange();
        assert!(a.finish_incoming(&b.public(), &[0; 32], 12).is_err());
        assert!(
            test_exchange()
                .finish_incoming(&b.public(), &b.commitment(), 12)
                .is_err()
        );
    }
}
