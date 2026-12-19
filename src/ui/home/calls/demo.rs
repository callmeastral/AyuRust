use super::*;
impl Desk {
    pub(in crate::ui::home) fn demo_calls(&self, q: CallQuery) -> CallPage {
        let now = chrono::Utc::now().timestamp();
        let mut page = CallPage::default();
        let mut users = self
            .chats
            .values()
            .filter(|v| v.kind == Kind::User && v.id > 0)
            .map(|v| v.id)
            .collect::<Vec<_>>();
        users.sort_unstable();
        users.truncate(6);
        if users.is_empty() {
            return page;
        }
        for i in 0..294 {
            let n = i as usize;
            let chat = users[[0, 2, 1, 3, 4, 0, 5, 2, 4, 3, 1][n % 11] % users.len()];
            let end = match n % 9 {
                1 | 6 => CallEnd::Missed,
                4 => CallEnd::Busy,
                7 => CallEnd::Disconnected,
                _ => CallEnd::Normal,
            };
            let outgoing = n % 9 == 2 || n % 9 == 4 || n % 9 == 6 || n % 9 == 8;
            let entry = CallEntry {
                chat,
                id: 1_910_001_001 - i,
                time: now - 580 - i64::from(i).pow(2) * 970,
                expires: None,
                call: CallInfo {
                    video: n % 5 == 2 || n % 5 == 3,
                    outgoing,
                    seconds: if matches!(end, CallEnd::Missed | CallEnd::Busy) {
                        0
                    } else {
                        [228, 35, 845, 165, 78, 1346, 24, 79, 46][n % 9]
                    },
                    end,
                },
            };
            if q.accepts(entry, now) {
                if page.records.len() >= 40 {
                    page.next = page.records.last().unwrap().id;
                    break;
                }
                page.peers
                    .entry(chat)
                    .or_insert_with(|| self.chats[&chat].clone());
                page.records.push(entry);
            }
        }
        page
    }
    pub(in crate::ui::home) fn sample_calls(&mut self, mode: &str) {
        self.open_calls((mode == "peer-calls").then_some(101), mode == "missed")
    }
}
