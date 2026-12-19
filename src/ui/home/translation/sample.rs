//! Hand-written sample pairs used only by the disconnected demo.
use super::*;

const EN: &str = "Let's meet at the coffee shop at 3:30 PM. It takes about forty minutes to get to the lake, so we'll have time for a walk.";
const RU: &str = "Давай в 15:30 у кофейни. До озера минут сорок, ещё успеем погулять.";
const KK: &str = "Сағат 15:30-да кофехананың алдында кездесейік. Көлге дейін шамамен қырық минут жүреміз, серуендеуге де үлгереміз.";
const PAIRS: &[(&str, &str)] = &[
    (RU, EN),
    (
        "Может, поедем к озеру? Я нашла там новую смотровую площадку.",
        "How about a trip to the lake? I found a new lookout point there.",
    ),
    (
        "Посмотри, какой оттуда вид",
        "Look at the view from up there.",
    ),
    (
        "Красота! Давно хотел туда выбраться.",
        "Beautiful! I've wanted to go there for ages.",
    ),
    ("Во сколько лучше выехать?", "When should we leave?"),
    (
        "Договорились. Возьму камеру и термос.",
        "Deal. I'll bring a camera and a thermos.",
    ),
    (
        "Тогда с меня булочки к чаю ☕",
        "I'll bring some pastries to go with the tea ☕",
    ),
    (
        "Скину точку на карте чуть позже",
        "I'll send you the location on the map a little later.",
    ),
];

pub(super) fn sample(source: &str, target: &str) -> Option<&'static str> {
    if [RU, EN, KK].contains(&source) {
        return match target {
            "kk" => Some(KK),
            "ru" => Some(RU),
            "en" => Some(EN),
            "es" => Some(
                "Quedemos a las 15:30 en la cafetería. Se tarda unos cuarenta minutos en llegar al lago, así que tendremos tiempo para dar un paseo.",
            ),
            "fr" => Some(
                "Retrouvons-nous à 15 h 30 devant le café. Le trajet jusqu’au lac prend environ quarante minutes. On aura le temps de se promener.",
            ),
            "de" => Some(
                "Treffen wir uns um 15:30 Uhr vor dem Café. Zum See brauchen wir etwa vierzig Minuten, dann haben wir noch Zeit für einen Spaziergang.",
            ),
            _ => None,
        };
    }
    let &(ru, en) = PAIRS
        .iter()
        .find(|pair| pair.0 == source || pair.1 == source)?;
    match target {
        "ru" => Some(ru),
        "en" => Some(en),
        _ => None,
    }
}
pub(in crate::ui::home) fn benchmark_pair(id: MsgId) -> (&'static str, &'static str) {
    PAIRS[id.unsigned_abs() as usize % PAIRS.len()]
}
fn styled(text: &str) -> Vec<Entity> {
    let mut tokens = Vec::new();
    for time in ["15:30", "3:30 PM", "15 h 30"] {
        if let Some(start) = text.find(time) {
            tokens.push(Entity {
                start,
                end: start + time.len(),
                kind: EntityType::Bold,
            });
        }
    }
    tokens
}
impl Desk {
    pub(in crate::ui::home) fn demo_translation(
        &self,
        chat: ChatId,
        ids: &[MsgId],
        language: &str,
        automatic: bool,
    ) -> Result<Reply, String> {
        let mut values = Vec::with_capacity(ids.len());
        for &id in ids {
            let Some(m) = self.histories.get(&chat).and_then(|h| h.get(id)) else {
                return Err("Сообщение недоступно".into());
            };
            let Some(value) = sample(&m.text, language) else {
                if automatic || ids.len() > 1 {
                    values.push(Translation::default());
                    continue;
                }
                return Err(
                    "В демо для этого текста нет такого перевода. Для примера выберите английский."
                        .into(),
                );
            };
            values.push(Translation {
                text: value.into(),
                entities: styled(value),
            });
        }
        Ok(Reply::Translated(values))
    }
    pub(in crate::ui::home) fn translation_scene(&mut self, scene: &str, prefs: &Prefs) {
        if !self.offline() {
            return;
        }
        let Some(c) = self.active else { return };
        let Some(h) = self.histories.get_mut(&c) else {
            return;
        };
        let Some(mut msg) = h
            .iter()
            .rev()
            .take(16)
            .find(|m| m.text == RU)
            .or_else(|| h.latest())
            .cloned()
        else {
            return;
        };
        let id = msg.id;
        msg.text = EN.into();
        msg.entities = styled(EN).into();
        if scene == "translation-spoiler" {
            msg.entities[0].kind = EntityType::Spoiler;
        }
        h.upsert(msg);
        self.local.translation_language = if scene == "translation-kk" {
            "kk"
        } else {
            "ru"
        }
        .into();
        self.open_translation(c, id, prefs);
        if scene == "translation-inline"
            && let Some(ticket) = self.tools.reader.pending
        {
            let answer = self.demo_translation(c, &[id], "ru", false);
            self.cancel_read(ticket);
            self.translation_result(ticket, answer, prefs);
            self.show_in_chat(prefs);
        }
        if scene == "translation-picker" {
            self.tools.reader.choosing = true;
        }
    }
}
