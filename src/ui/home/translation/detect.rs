//! Offline language classification for chat suggestions and exclusions.
//! The UI passes only short samples for the active conversation. The
//! worker returns stamps and language tags, never the source text.
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use zeroize::Zeroizing;

pub(super) type Tag = &'static str;
pub(super) type Key = (MsgId, u64);
pub(super) type Sample = (Key, Zeroizing<String>);
pub(super) type Found = (Key, Option<Tag>);

pub(super) fn sample(m: &Message) -> Sample {
    let line = m.text.chars().take(384).collect::<String>();
    ((m.id, stamp(m)), Zeroizing::new(line))
}

pub(super) fn system() -> &'static str {
    static LOCALE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    LOCALE.get_or_init(|| {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
            let mut buf = [0u16; 85];
            // SAFETY: GetUserDefaultLocaleName writes at most buf.len() UTF-16 units.
            let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
            if (2..=buf.len() as i32).contains(&n) {
                let locale = String::from_utf16_lossy(&buf[..n as usize - 1]);
                return match locale.split('-').next().unwrap_or_default() {
                    "nb" | "nn" => "no".to_owned(),
                    tag => tag.to_ascii_lowercase(),
                };
            }
        }
        String::new()
    })
}

fn recognize(text: &str) -> Option<Tag> {
    let natural = Zeroizing::new(
        text.split_whitespace()
            .filter(|s| !s.contains("://") && !s.starts_with(['@', '/', '#']) && !s.contains('@'))
            .collect::<Vec<_>>()
            .join(" "),
    );
    let letters = natural.chars().filter(|c| c.is_alphabetic()).count();
    if letters < 5 {
        return None;
    }
    // Kazakh Cyrillic is not covered by the current whatlang model.
    // Look for two or more letters characteristic of its alphabet.
    let mut distinctive = 0;
    let mut other = 0;
    for ch in natural.chars() {
        match ch {
            'Ә' | 'ә' | 'Ғ' | 'ғ' | 'Қ' | 'қ' | 'Ұ' | 'ұ' => distinctive += 1,
            'Ң' | 'ң' | 'І' | 'і' | 'Ө' | 'ө' | 'Ү' | 'ү' => other += 1,
            _ => (),
        }
    }
    if distinctive > 0 && distinctive + other >= 2 {
        return Some("kk");
    }
    // Short chat replies can look like a neighboring language to a
    // trigram model. Require at least two distinct high-frequency words.
    let lower = Zeroizing::new(natural.to_lowercase());
    let mut ru = HashSet::new();
    let mut en = HashSet::new();
    for word in lower.split(|c: char| !c.is_alphabetic()) {
        match word {
            "привет"
            | "здравствуйте"
            | "как"
            | "дела"
            | "сегодня"
            | "завтра"
            | "вчера"
            | "мне"
            | "меня"
            | "тебя"
            | "тебе"
            | "мы"
            | "вы"
            | "они"
            | "это"
            | "давай"
            | "будет"
            | "сейчас"
            | "уже"
            | "очень"
            | "только"
            | "буду"
            | "там"
            | "здесь"
            | "пока"
            | "хорошо"
            | "спасибо"
            | "есть"
            | "можно"
            | "что"
            | "который"
            | "пожалуйста"
            | "будем"
            | "когда"
            | "почему"
            | "время"
            | "вечером"
            | "сделать"
            | "где"
            | "знаю"
            | "через"
            | "после"
            | "потом"
            | "тоже"
            | "если"
            | "позже"
            | "хочу" => {
                ru.insert(word);
            }
            "the" | "are" | "you" | "we" | "about" | "this" | "that" | "there" | "thanks"
            | "hello" | "will" | "would" | "bring" | "with" | "from" | "have" | "what" | "can"
            | "should" | "when" | "which" | "please" | "some" | "how" | "they" | "just"
            | "like" | "going" | "your" | "send" | "tomorrow" | "today" => {
                en.insert(word);
            }
            _ => (),
        }
    }
    if ru.len() >= 2 && en.is_empty() && !lower.contains(['є', 'ї', 'і', 'ў']) {
        return Some("ru");
    }
    if en.len() >= 2 && ru.is_empty() && natural.is_ascii() {
        return Some("en");
    }
    let info = whatlang::detect(&natural)?;
    if !info.is_reliable() && info.confidence() < 0.58 {
        return None;
    }
    let tag = match info.lang().code() {
        "eng" => "en",
        "rus" => "ru",
        "cmn" => "zh",
        "spa" => "es",
        "por" => "pt",
        "ita" => "it",
        "ben" => "bn",
        "fra" => "fr",
        "deu" => "de",
        "ukr" => "uk",
        "kat" => "ka",
        "ara" => "ar",
        "hin" => "hi",
        "jpn" => "ja",
        "heb" => "he",
        "yid" => "yi",
        "pol" => "pl",
        "amh" => "am",
        "kor" => "ko",
        "nob" => "no",
        "dan" => "da",
        "swe" => "sv",
        "fin" => "fi",
        "tur" => "tr",
        "nld" => "nl",
        "hun" => "hu",
        "ces" => "cs",
        "ell" => "el",
        "bul" => "bg",
        "bel" => "be",
        "mar" => "mr",
        "kan" => "kn",
        "ron" => "ro",
        "slv" => "sl",
        "hrv" => "hr",
        "srp" => "sr",
        "mkd" => "mk",
        "lit" => "lt",
        "lav" => "lv",
        "est" => "et",
        "tam" => "ta",
        "vie" => "vi",
        "urd" => "ur",
        "tha" => "th",
        "guj" => "gu",
        "uzb" => "uz",
        "pan" => "pa",
        "aze" => "az",
        "ind" => "id",
        "tel" => "te",
        "pes" => "fa",
        "mal" => "ml",
        "nep" => "ne",
        "sin" => "si",
        "khm" => "km",
        "tuk" => "tk",
        "afr" => "af",
        "slk" => "sk",
        "cat" => "ca",
        "hye" => "hy",
        _ => return None,
    };
    Some(tag)
}

/// Telegram's suggestion thresholds. Keep comparisons in integers at
/// the boundaries, counting unidentified samples in the denominator.
pub(super) fn suggestion(
    tags: impl Iterator<Item = Option<Tag>>,
    system: &str,
    excluded: &HashSet<String>,
) -> Option<Tag> {
    let (mut total, mut known, mut foreign) = (0usize, 0usize, 0usize);
    let mut hits = HashMap::new();
    let mut best = None;
    let mut peak = 0;
    for tag in tags {
        total += 1;
        let Some(lang) = tag else { continue };
        known += 1;
        if lang == system || lang == "ru" || excluded.contains(lang) {
            continue;
        }
        foreign += 1;
        let n = hits.entry(lang).or_insert(0usize);
        *n += 1;
        if *n > peak {
            peak = *n;
            best = Some(lang)
        }
    }
    if total >= 8 && known * 100 >= total * 35 && foreign * 100 >= known * 65 {
        best
    } else {
        None
    }
}

pub(super) struct Job {
    submit: mpsc::SyncSender<Vec<Sample>>,
    rx: mpsc::Receiver<Vec<Found>>,
    stopped: Arc<AtomicBool>,
    pending: bool,
}
impl Job {
    fn new(ctx: &Context) -> std::io::Result<Self> {
        let (submit, input) = mpsc::sync_channel::<Vec<Sample>>(1);
        let (tx, rx) = mpsc::sync_channel(1);
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("chat-language".into())
            .spawn(move || {
                // Reuse one lazy worker during bursts. Drop closes its input
                // channel so an idle conversation requires no polling timer.
                while let Ok(lines) = input.recv() {
                    let mut out = Vec::with_capacity(lines.len());
                    for (key, text) in lines {
                        if stop.load(Ordering::Acquire) {
                            return;
                        }
                        out.push((key, recognize(&text)));
                    }
                    if tx.try_send(out).is_err() {
                        return;
                    }
                    crate::ui::launch::request_animation(&ctx);
                }
            })?;
        Ok(Self {
            submit,
            rx,
            stopped,
            pending: false,
        })
    }
    pub(super) fn start(
        worker: &mut Option<Self>,
        lines: Vec<Sample>,
        ctx: &Context,
    ) -> std::io::Result<()> {
        let job = match worker {
            Some(v) => v,
            None => worker.insert(Self::new(ctx)?),
        };
        if job.pending || job.submit.try_send(lines).is_err() {
            return Err(std::io::Error::other("language worker busy"));
        }
        job.pending = true;
        Ok(())
    }
    pub(super) fn pending(&self) -> bool {
        self.pending
    }
    pub(super) fn poll(&mut self) -> Result<Vec<Found>, mpsc::TryRecvError> {
        let found = self.rx.try_recv()?;
        self.pending = false;
        Ok(found)
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn threshold_boundaries_include_unknowns_and_language_preferences() {
        let no = HashSet::new();
        let when = |n: usize, f: usize, r: usize| {
            suggestion(
                (0..n).map(|i| {
                    if i < f {
                        Some("fr")
                    } else if i < f + r {
                        Some("ru")
                    } else {
                        None
                    }
                }),
                "en",
                &no,
            )
        };
        assert_eq!(when(7, 7, 0), None);
        assert_eq!(when(8, 2, 0), None);
        assert_eq!(when(8, 2, 1), Some("fr"));
        assert_eq!(when(20, 6, 0), None);
        assert_eq!(when(20, 7, 0), Some("fr"));
        assert_eq!(when(20, 13, 7), Some("fr"));
        assert_eq!(when(20, 12, 8), None);
        let english = std::iter::repeat_n(Some("en"), 8);
        assert_eq!(suggestion(english.clone(), "en", &no), None);
        assert_eq!(
            suggestion(english.clone(), "kk", &HashSet::from(["en".to_string()])),
            None
        );
        assert_eq!(suggestion(english, "kk", &no), Some("en"));
    }
    #[test]
    fn native_detector_is_local_and_ignores_contact_handles() {
        assert_eq!(
            recognize(
                "Let's meet at the coffee shop in the afternoon, then take the bus together and go for a walk by the lake."
            ),
            Some("en")
        );
        assert_eq!(
            recognize(
                "Сағат 15:30-да кофехананың алдында кездесейік. Көлге дейін шамамен қырық минут жүреміз."
            ),
            Some("kk")
        );
        assert_eq!(
            recognize("Привет, как прошла поездка к озеру? Мне очень понравились твои фотографии."),
            Some("ru")
        );
        assert_eq!(
            recognize("@username https://example.org/some-words-here 123 ✓"),
            None
        );
    }
}
