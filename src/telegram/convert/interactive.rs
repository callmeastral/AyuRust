use super::*;
use grammers_client::tl::types as tt;
pub(super) fn poll(data: &tt::MessageMediaPoll, sent: i64, forwarded: bool) -> Survey {
    let te::Poll::Poll(p) = &data.poll;
    let te::PollResults::Results(r) = &data.results;
    let te::TextWithEntities::Entities(question) = &p.question;
    let choices = p
        .answers
        .iter()
        .filter_map(|a| {
            let te::PollAnswer::Answer(item) = a else {
                return None;
            };
            let te::TextWithEntities::Entities(text) = &item.text;
            let result = r.results.as_ref().and_then(|v| {
                v.iter()
                    .map(|te::PollAnswerVoters::Voters(v)| v)
                    .find(|v| v.option == item.option)
            });
            Some(PollOption {
                text: text.text.clone(),
                key: item.option.clone(),
                votes: result.and_then(|v| v.voters),
                chosen: result.is_some_and(|v| v.chosen),
                correct: result.is_some_and(|v| v.correct),
                added_by: item.added_by.clone().map(|v| id(v.into())),
                added_at: item.date.map(i64::from),
            })
        })
        .collect();
    Survey {
        id: p.id,
        question: question.text.clone(),
        closed: p.closed,
        creator: p.creator && !forwarded,
        closes_at: p.close_date.filter(|n| *n > 0).map(i64::from).or_else(|| {
            p.close_period
                .filter(|v| *v > 0)
                .map(|n| sent.saturating_add(n.into()))
        }),
        access: if p.subscribers_only || p.countries_iso2.is_some() {
            VoteAccess::Checking
        } else {
            VoteAccess::Allowed
        },
        open_answers: p.open_answers && !forwarded,
        remove_period: None,
        capacity: None,
        multiple: p.multiple_choice,
        public: p.public_voters,
        quiz: p.quiz,
        change_allowed: !p.revoting_disabled && !p.quiz,
        hidden: p.hide_results_until_close,
        choices,
        total: r.total_voters.unwrap_or(0),
        explanation: r.solution.clone().unwrap_or_default(),
    }
}

fn color(style: &Option<te::KeyboardButtonStyle>) -> u8 {
    match style {
        Some(te::KeyboardButtonStyle::Style(s)) if s.bg_danger => 3,
        Some(te::KeyboardButtonStyle::Style(s)) if s.bg_success => 2,
        Some(te::KeyboardButtonStyle::Style(s)) if s.bg_primary => 1,
        _ => 0,
    }
}

pub(super) fn buttons(markup: &te::ReplyMarkup) -> Option<BotBoard> {
    use KeyAction as A;
    use te::{ButtonType as B, InlineButtonType as I, ReplyMarkup as R};
    let mut out: BotBoard = match markup {
        R::ReplyInlineMarkup(m) => m
            .rows
            .iter()
            .take(64)
            .map(|te::KeyboardInlineButtonRow::Row(row)| {
                row.buttons
                    .iter()
                    .take(8)
                    .map(|te::KeyboardInlineButton::Button(b)| {
                        let action = match &b.r#type {
                            I::Url(u) => A::Link(u.url.clone()),
                            I::Callback(cb) if !cb.requires_password => {
                                A::Callback(cb.data.clone())
                            }
                            I::Callback(_) => A::Unavailable(
                                "Для этой операции нужна дополнительная проверка в Telegram",
                            ),
                            I::Copy(v) => A::Copy(v.copy_text.clone()),
                            I::UserProfile(u) => A::User(u.user_id),
                            I::SwitchInline(v) => A::Query {
                                query: v.query.clone(),
                                same: v.same_peer,
                                targets: v
                                    .peer_types
                                    .iter()
                                    .flatten()
                                    .map(|kind| {
                                        use crate::model::InlineTarget as T;
                                        use te::InlineQueryPeerType as P;
                                        match kind {
                                            P::Pm => T::User,
                                            P::BotPm => T::Bot,
                                            P::SameBotPm => T::SameBot,
                                            P::Chat => T::Group,
                                            P::Megagroup => T::Supergroup,
                                            P::Broadcast => T::Channel,
                                        }
                                    })
                                    .collect(),
                            },
                            I::Disabled => A::Unavailable("Кнопка отключена ботом"),
                            I::Buy => {
                                A::Unavailable("Оплата через бота в этой сборке не поддерживается")
                            }
                            I::WebView(_) | I::Game => A::Unavailable(
                                "Для мини-приложения нужен клиент с поддержкой Telegram Web Apps",
                            ),
                            _ => A::Unavailable(
                                "Для этого действия откройте бота в официальном клиенте",
                            ),
                        };
                        BotKey {
                            title: b.text.clone(),
                            action,
                            color: color(&b.style),
                        }
                    })
                    .collect()
            })
            .collect(),
        R::ReplyKeyboardMarkup(m) => m
            .rows
            .iter()
            .take(64)
            .map(|te::KeyboardButtonRow::Row(row)| {
                row.buttons
                    .iter()
                    .take(8)
                    .map(|te::KeyboardButton::Button(b)| {
                        let action = match &b.r#type {
                            B::Default => A::Draft(b.text.clone()),
                            B::RequestPoll(p) => A::Poll(p.quiz),
                            B::RequestPhone => A::Unavailable(
                                "Бот запрашивает номер телефона. Контакты не переданы",
                            ),
                            B::RequestGeoLocation => {
                                A::Unavailable("Бот запрашивает геопозицию. Координаты не переданы")
                            }
                            _ => A::Unavailable("Кнопка требует расширенных возможностей Telegram"),
                        };
                        BotKey {
                            title: b.text.clone(),
                            action,
                            color: color(&b.style),
                        }
                    })
                    .collect()
            })
            .collect(),
        _ => return None,
    };
    out.retain(|r| !r.is_empty());
    (!out.is_empty()).then_some(out)
}
