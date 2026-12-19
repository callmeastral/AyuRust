//! Keep the ICE credentials and DTLS identity stable while the authenticated
//! call round trip selects the payload types for the media engine.
use super::*;
use sha2::{Digest, Sha256};
use str0m::config::DtlsCert;

#[derive(Serialize)]
struct Local<'a> {
    ssrc: i32,
    ufrag: &'a str,
    pwd: &'a str,
    fingerprints: [Identity<'a>; 1],
    #[serde(rename = "ssrc-groups", skip_serializing_if = "Option::is_none")]
    groups: Option<[Pair; 1]>,
}
#[derive(Serialize)]
struct Pair {
    semantics: &'static str,
    sources: [i32; 2],
}
#[derive(Serialize)]
struct Identity<'a> {
    hash: &'a str,
    fingerprint: &'a str,
    setup: &'a str,
}

pub(crate) struct Offer {
    pub source: i32,
    pub(super) ice: IceCreds,
    pub(super) cert: DtlsCert,
    pub(super) camera: Option<[i32; 2]>,
}
fn fresh(used: &[i32]) -> i32 {
    loop {
        let v = rand::random::<i32>();
        if v != 0 && !used.contains(&v) {
            return v;
        }
    }
}
impl Offer {
    pub fn camera_source(&self) -> Option<i32> {
        self.camera.map(|v| v[0])
    }
    pub fn new(reserve_camera: bool) -> Result<Self> {
        let cert = str0m::crypto::from_feature_flags()
            .dtls_provider
            .generate_certificate()
            .context("Не удалось подготовить ключ соединения")?;
        let source = fresh(&[]);
        let camera = reserve_camera.then(|| {
            let main = fresh(&[source]);
            [main, fresh(&[source, main])]
        });
        Ok(Self {
            source,
            ice: IceCreds::new(),
            cert,
            camera,
        })
    }
    pub fn offer(&self) -> Result<Zeroizing<String>> {
        let fp = Fingerprint {
            hash_func: "sha-256".into(),
            bytes: Sha256::digest(&self.cert.certificate).to_vec(),
        }
        .to_string();
        let (hash, fingerprint) = fp.split_once(' ').context("Ошибка отпечатка")?;
        ensure!(
            hash == "sha-256" && fingerprint.len() == 95,
            "Ошибка отпечатка"
        );
        Ok(Zeroizing::new(serde_json::to_string(&Local {
            ssrc: self.source,
            ufrag: &self.ice.ufrag,
            pwd: &self.ice.pass,
            fingerprints: [Identity {
                hash,
                fingerprint,
                setup: "passive",
            }],
            groups: self.camera.map(|sources| {
                [Pair {
                    semantics: "FID",
                    sources,
                }]
            }),
        })?))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct H264 {
    pub pt: u8,
    pub rtx: Option<u8>,
    pub profile: u32,
}
fn dynamic(v: &Value) -> Option<u8> {
    let n = u8::try_from(number(v)?).ok()?;
    ((96..=127).contains(&n) && n != 111).then_some(n)
}
fn named(v: &Value, name: &str) -> bool {
    v["name"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case(name))
        && (v["clockrate"].is_null()
            || v["clockrate"].as_u64() == Some(90000)
            || v["clockrate"].as_str() == Some("90000"))
}
impl H264 {
    pub fn parse(video: &Value) -> Option<Self> {
        let codecs = video["payload-types"]
            .as_array()
            .filter(|c| c.len() <= 64)?;
        let unique = |pt: u8| {
            codecs
                .iter()
                .filter(|f| dynamic(&f["id"]) == Some(pt))
                .count()
                == 1
        };
        codecs.iter().filter(|c| named(c, "H264")).find_map(|c| {
            let pt = dynamic(&c["id"]).filter(|v| unique(*v))?;
            let p = &c["parameters"];
            if !p["packetization-mode"].is_null() && number(&p["packetization-mode"]) != Some(1) {
                return None;
            }
            let profile = match p["profile-level-id"].as_str() {
                None => 0x42e01f,
                Some(raw) if raw.len() == 6 && raw.bytes().all(|b| b.is_ascii_hexdigit()) => {
                    u32::from_str_radix(raw, 16).ok()?
                }
                _ => return None,
            };
            if !matches!(profile >> 16, 0x42 | 0x4d | 0x64) {
                return None;
            }
            let rtx = codecs
                .iter()
                .filter(|t| named(t, "rtx") && dynamic(&t["parameters"]["apt"]) == Some(pt))
                .find_map(|t| dynamic(&t["id"]).filter(|&v| unique(v) && v != pt));
            Some(Self { pt, rtx, profile })
        })
    }
}
