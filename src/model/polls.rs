use super::*;

pub const MAX_CHOICES: usize = 12;
pub const MAX_POLL_SECONDS: i32 = 2_628_000;
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoteAccess {
    #[default]
    Allowed,
    Checking,
    Country,
    Subscribers,
    Unavailable,
}
impl VoteAccess {
    pub fn reason(self) -> Option<&'static str> {
        match self {
            Self::Allowed => None,
            Self::Checking => Some("Проверяем условия голосования…"),
            Self::Country => Some("Голосование доступно только в выбранных странах"),
            Self::Subscribers => Some("Нужно было подписаться хотя бы за сутки до публикации"),
            Self::Unavailable => Some("Не удалось проверить условия голосования"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PollEdit {
    Stop,
    Add(String),
    Remove(Vec<u8>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PollOption {
    pub text: String,
    pub key: Vec<u8>,
    pub votes: Option<i32>,
    pub chosen: bool,
    pub correct: bool,
    pub added_by: Option<ChatId>,
    pub added_at: Option<i64>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Survey {
    pub id: i64,
    pub question: String,
    pub creator: bool,
    pub closed: bool,
    pub closes_at: Option<i64>,
    pub access: VoteAccess,
    pub open_answers: bool,
    pub remove_period: Option<i64>,
    pub capacity: Option<usize>,
    pub multiple: bool,
    pub public: bool,
    pub quiz: bool,
    pub change_allowed: bool,
    pub hidden: bool,
    pub total: i32,
    pub choices: Vec<PollOption>,
    pub explanation: String,
}
impl Survey {
    pub fn expired(&self, now: i64) -> bool {
        self.closed || self.closes_at.is_some_and(|at| at <= now)
    }
    pub fn can_vote(&self, now: i64) -> bool {
        !self.expired(now)
            && self.access == VoteAccess::Allowed
            && (!self.voted() || self.change_allowed)
    }
    pub fn validate_vote(&self, opts: &[Vec<u8>], now: i64) -> Result<(), &'static str> {
        if !self.can_vote(now) {
            return Err("Голосование недоступно");
        }
        if !self.multiple && opts.len() > 1
            || opts.is_empty() && !self.voted()
            || opts.len() > self.choices.len()
            || opts
                .iter()
                .enumerate()
                .any(|(i, k)| opts[..i].contains(k) || !self.choices.iter().any(|o| &o.key == k))
        {
            return Err("Выберите доступные варианты");
        }
        Ok(())
    }
    pub fn can_add(&self, now: i64) -> bool {
        self.open_answers
            && !self.quiz
            && !self.expired(now)
            && self.access == VoteAccess::Allowed
            && self.choices.len() < self.capacity.unwrap_or(MAX_CHOICES)
    }
    pub fn can_remove(&self, opt: &PollOption, me: ChatId, now: i64) -> bool {
        self.open_answers
            && self.choices.len() > 2
            && !self.expired(now)
            && opt.added_by.is_some()
            && (self.creator
                || (me > 0
                    && opt.added_by == Some(me)
                    && opt.added_at.is_some_and(|date| {
                        date <= now && now - date < self.remove_period.unwrap_or(300)
                    })))
    }
    pub fn validate_edit(&self, edit: &PollEdit, me: ChatId, now: i64) -> Result<(), &'static str> {
        match edit {
            PollEdit::Stop if self.creator && !self.expired(now) => Ok(()),
            PollEdit::Add(s) if self.can_add(now) => {
                if !(1..=100).contains(&s.trim().encode_utf16().count()) {
                    return Err("Введите вариант длиной до 100 символов");
                }
                let value = s.trim().to_lowercase();
                if self
                    .choices
                    .iter()
                    .any(|c| c.text.trim().to_lowercase() == value)
                {
                    return Err("Такой ответ уже есть");
                }
                Ok(())
            }
            PollEdit::Remove(key)
                if self
                    .choices
                    .iter()
                    .any(|c| &c.key == key && self.can_remove(c, me, now)) =>
            {
                Ok(())
            }
            _ => Err("Управление этим опросом недоступно"),
        }
    }
    pub fn voted(&self) -> bool {
        self.choices.iter().any(|c| c.chosen)
    }
    pub fn results_visible(&self) -> bool {
        self.closed || (!self.hidden && self.voted())
    }
    pub fn percent(&self, index: usize) -> Option<u32> {
        let votes = self.choices.get(index)?.votes?.max(0) as f64;
        Some(
            (votes * 100. / self.total.max(1) as f64)
                .round()
                .clamp(0., 100.) as u32,
        )
    }
}
#[derive(Clone, Debug, Default)]
pub struct NewSurvey {
    pub question: String,
    pub answers: Vec<String>,
    pub quiz: bool,
    pub correct: Vec<usize>,
    pub solution: String,
    pub once: bool,
    pub shuffle: bool,
    pub hidden: bool,
    pub open_answers: bool,
    pub period: Option<i32>,
    pub public: bool,
    pub multiple: bool,
}
impl NewSurvey {
    pub fn toggle_correct(&mut self, i: usize) {
        if i >= self.answers.len() {
            return;
        }
        if let Some(n) = self.correct.iter().position(|v| *v == i) {
            self.correct.remove(n);
        } else {
            if !self.multiple {
                self.correct.clear();
            }
            self.correct.push(i);
            self.correct.sort_unstable();
        }
    }
    pub fn remove_answer(&mut self, i: usize) {
        if i >= self.answers.len() {
            return;
        }
        self.correct.retain(|v| *v != i);
        if self.answers.len() > 2 {
            self.answers.remove(i);
            for v in &mut self.correct {
                if *v > i {
                    *v -= 1;
                }
            }
        } else {
            self.answers[i].clear();
        }
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        let len = |s: &str| s.trim().encode_utf16().count();
        if !(1..=255).contains(&len(&self.question)) {
            return Err("Введите вопрос длиной до 255 символов");
        }
        if !(2..=MAX_CHOICES).contains(&self.answers.len())
            || self.answers.iter().any(|a| !(1..=100).contains(&len(a)))
        {
            return Err("Добавьте от 2 до 12 ответов, каждый длиной до 100 символов");
        }
        if self
            .answers
            .iter()
            .map(|s| s.trim().to_lowercase())
            .collect::<HashSet<_>>()
            .len()
            != self.answers.len()
        {
            return Err("Варианты ответов не должны повторяться");
        }
        if self.quiz {
            if self.open_answers {
                return Err("В викторину нельзя дописывать ответы");
            }
            if self.correct.is_empty()
                || !self.multiple && self.correct.len() != 1
                || self
                    .correct
                    .iter()
                    .enumerate()
                    .any(|(i, n)| *n >= self.answers.len() || self.correct[..i].contains(n))
            {
                return Err("Отметьте правильный ответ слева от варианта");
            }
            if len(&self.solution) > 200 || self.solution.trim().lines().count() > 3 {
                return Err("В пояснении можно оставить до 200 символов и трёх строк");
            }
        }
        if self
            .period
            .is_some_and(|n| !(5..=MAX_POLL_SECONDS).contains(&n))
        {
            return Err("Недопустимое время голосования");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn removing_an_answer_keeps_the_correct_mapping_and_validation() {
        let mut form = NewSurvey {
            question: "Сколько?".into(),
            answers: ["A", "B", "C", "D"].map(str::to_owned).to_vec(),
            quiz: true,
            ..Default::default()
        };
        assert!(form.validate().is_err());
        form.toggle_correct(0);
        form.toggle_correct(3);
        assert_eq!(form.correct, [3]);
        form.remove_answer(1);
        assert_eq!(form.correct, [2]);
        assert!(form.validate().is_ok());
        form.solution = "😎".repeat(101);
        assert!(form.validate().is_err());
        form.solution.clear();
        form.remove_answer(2);
        assert!(form.validate().is_err());
        form.toggle_correct(1);
        form.period = Some(MAX_POLL_SECONDS + 1);
        assert!(form.validate().is_err());
        form.period = Some(15);
        assert!(form.validate().is_ok());
        form.remove_answer(1);
        assert!(form.correct.is_empty());
        assert_eq!(form.answers.len(), 2);
    }
    #[test]
    fn public_addition_limits_and_timer_enforced() {
        let mut p = Survey {
            open_answers: true,
            closes_at: Some(1000),
            change_allowed: true,
            choices: vec![
                PollOption {
                    text: "а".into(),
                    key: vec![3],
                    ..Default::default()
                },
                PollOption {
                    text: "б".into(),
                    key: vec![7],
                    ..Default::default()
                },
                PollOption {
                    text: "в".into(),
                    key: vec![9],
                    added_by: Some(8),
                    added_at: Some(20),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert!(
            p.validate_edit(&PollEdit::Add(" А ".into()), 8, 20)
                .is_err()
        );
        let del = PollEdit::Remove(vec![9]);
        assert!(p.validate_edit(&del, 8, 319).is_ok());
        assert!(p.validate_edit(&del, 8, 320).is_err());
        assert!(p.validate_edit(&del, 9, 25).is_err());
        assert!(p.validate_edit(&PollEdit::Stop, 8, 25).is_err());
        p.creator = true;
        assert!(p.validate_edit(&del, 9, 450).is_ok());
        assert!(p.validate_edit(&PollEdit::Stop, 8, 25).is_ok());
        assert!(p.validate_vote(&[vec![9]], 999).is_ok());
        assert!(p.validate_vote(&[vec![9]], 1000).is_err());
        assert!(p.validate_vote(&[vec![3], vec![9]], 999).is_err());
        p.multiple = true;
        assert!(p.validate_vote(&[vec![3], vec![9]], 999).is_ok());
        assert!(p.validate_vote(&[vec![9], vec![9]], 999).is_err());
        assert!(p.validate_vote(&[vec![22]], 999).is_err());
    }
}
