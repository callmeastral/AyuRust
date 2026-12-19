/// The Telegram RPC takes a two-letter ISO 639-1 code.
/// Aliases also make native names searchable in a Russian UI.
pub(in crate::ui::home) type Language = (&'static str, &'static str, &'static str);
pub(super) const ALL: &[Language] = &[
    ("ru", "Русский", "russian"),
    ("en", "Английский", "english"),
    ("kk", "Казахский", "қазақша қазақ тілі kazakh"),
    ("uk", "Украинский", "українська ukrainian"),
    ("de", "Немецкий", "deutsch german"),
    ("fr", "Французский", "français francais french"),
    ("es", "Испанский", "español espanol spanish"),
    ("zh", "Китайский", "中文 汉语 chinese"),
    ("tr", "Турецкий", "türkçe turkce turkish"),
    (
        "az",
        "Азербайджанский",
        "azərbaycan azərbaycan dili azerbaijani",
    ),
    ("sq", "Албанский", "shqip albanian"),
    ("am", "Амхарский", "አማርኛ amharic"),
    ("ar", "Арабский", "العربية arabic"),
    ("hy", "Армянский", "հայերեն armenian"),
    ("af", "Африкаанс", "afrikaans"),
    ("eu", "Баскский", "euskara basque"),
    ("be", "Белорусский", "беларуская belarusian"),
    ("bn", "Бенгальский", "বাংলা bengali bangla"),
    ("bg", "Болгарский", "български bulgarian"),
    ("bs", "Боснийский", "bosanski bosnian"),
    ("cy", "Валлийский", "cymraeg welsh"),
    ("hu", "Венгерский", "magyar hungarian"),
    ("vi", "Вьетнамский", "tiếng việt vietnamese"),
    ("gl", "Галисийский", "galego galician"),
    ("el", "Греческий", "ελληνικά greek"),
    ("ka", "Грузинский", "ქართული georgian"),
    ("gu", "Гуджарати", "ગુજરાતી gujarati"),
    ("da", "Датский", "dansk danish"),
    ("he", "Иврит", "עברית hebrew"),
    ("yi", "Идиш", "ייִדיש yiddish"),
    ("id", "Индонезийский", "bahasa indonesia indonesian"),
    ("ga", "Ирландский", "gaeilge irish"),
    ("is", "Исландский", "íslenska icelandic"),
    ("it", "Итальянский", "italiano italian"),
    ("kn", "Каннада", "ಕನ್ನಡ kannada"),
    ("ca", "Каталанский", "català catalan каталонский"),
    ("ko", "Корейский", "한국어 korean"),
    ("ku", "Курдский", "kurdî kurdish"),
    ("km", "Кхмерский", "ភាសាខ្មែរ khmer"),
    ("ky", "Кыргызский", "кыргызча киргизский kyrgyz"),
    ("lo", "Лаосский", "ລາວ lao"),
    ("lv", "Латышский", "latviešu latvian"),
    ("lt", "Литовский", "lietuvių lithuanian"),
    ("lb", "Люксембургский", "lëtzebuergesch luxembourgish"),
    ("mk", "Македонский", "македонски macedonian"),
    ("ms", "Малайский", "bahasa melayu malay"),
    ("ml", "Малаялам", "മലയാളം malayalam"),
    ("mt", "Мальтийский", "malti maltese"),
    ("mr", "Маратхи", "मराठी marathi"),
    ("mn", "Монгольский", "монгол mongolian"),
    ("ne", "Непальский", "नेपाली nepali"),
    ("nl", "Нидерландский", "nederlands dutch голландский"),
    ("no", "Норвежский", "norsk bokmål norwegian"),
    ("pa", "Панджаби", "ਪੰਜਾਬੀ punjabi"),
    ("fa", "Персидский", "فارسی фарси persian farsi"),
    ("pl", "Польский", "polski polish"),
    ("pt", "Португальский", "português portugues portuguese"),
    ("ro", "Румынский", "română romanian"),
    ("sr", "Сербский", "српски srpski serbian"),
    ("si", "Сингальский", "සිංහල sinhala"),
    ("sk", "Словацкий", "slovenčina slovak"),
    ("sl", "Словенский", "slovenščina slovenian"),
    ("sw", "Суахили", "kiswahili swahili"),
    ("tg", "Таджикский", "тоҷикӣ tajik"),
    ("th", "Тайский", "ไทย thai"),
    ("ta", "Тамильский", "தமிழ் tamil"),
    ("tt", "Татарский", "татарча tatar"),
    ("te", "Телугу", "తెలుగు telugu"),
    ("tk", "Туркменский", "türkmençe turkmen"),
    ("uz", "Узбекский", "oʻzbek o'zbek ўзбекча uzbek"),
    ("ur", "Урду", "اردو urdu"),
    ("fi", "Финский", "suomi finnish"),
    ("hi", "Хинди", "हिन्दी hindi"),
    ("hr", "Хорватский", "hrvatski croatian"),
    ("cs", "Чешский", "čeština czech"),
    ("sv", "Шведский", "svenska swedish"),
    ("et", "Эстонский", "eesti estonian"),
    ("ja", "Японский", "日本語 japanese"),
];

pub(super) fn find(code: &str) -> Language {
    ALL.iter().copied().find(|s| s.0 == code).unwrap_or(ALL[0])
}
pub(super) fn search(query: &str) -> Vec<Language> {
    let key = query.trim().to_lowercase();
    if key.is_empty() {
        return ALL.to_vec();
    }
    let mut options: Vec<_> = ALL
        .iter()
        .copied()
        .filter(|(code, title, native)| {
            *code == key || title.to_lowercase().contains(&key) || native.contains(&key)
        })
        .collect();
    options.sort_by_key(|v| {
        if v.0 == key {
            0
        } else if v.1.to_lowercase().starts_with(&key) || v.2.starts_with(&key) {
            1
        } else {
            2
        }
    });
    options
}

#[test]
fn unique_iso_codes_and_search_in_three_scripts() {
    let mut seen = std::collections::HashSet::new();
    for (code, name, _) in ALL {
        assert!(
            seen.insert(code)
                && code.len() == 2
                && code.bytes().all(|v| v.is_ascii_lowercase())
                && !name.is_empty()
        );
        assert_eq!(search(code)[0].0, *code);
    }
    for (term, tag) in [
        ("ҚАЗ", "kk"),
        ("uk", "uk"),
        ("Deutsch", "de"),
        ("english", "en"),
        ("日本語", "ja"),
        ("араб", "ar"),
        ("汉语", "zh"),
    ] {
        assert_eq!(search(term)[0].0, tag);
    }
    assert_eq!(find("invalid").0, "ru")
}
