use super::*;
use crate::telegram::SearchSpec;

const CAP: usize = 768;
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(super) enum After {
    #[default]
    Stop,
    Next,
    One,
    All,
}
impl After {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Stop => "Остановить",
            Self::Next => "По порядку",
            Self::One => "Повторять одну",
            Self::All => "По кругу",
        }
    }
    pub(super) fn cycle(self) -> Self {
        match self {
            Self::Stop => Self::Next,
            Self::Next => Self::One,
            Self::One => Self::All,
            Self::All => Self::Stop,
        }
    }
}

pub(super) struct Playlist {
    pub(super) chat: ChatId,
    pub(super) kind: FindKind,
    pub(super) items: Vec<Message>,
    pub(super) current: MsgId,
    pub(super) after: After,
    pub(super) query: String,
    pub(super) visible: Vec<usize>,
    pub(super) focus: bool,
    pub(super) loading: Option<Ticket>,
    pub(super) more: Option<MsgId>,
    pub(super) error: bool,
    thread: Option<MsgId>,
}

fn supported(m: &Message, kind: FindKind, now: i64) -> bool {
    m.id > 0
        && !m.media.expiring
        && m.meta.pending.is_none()
        && m.media.size <= crate::sound::MAX_AUDIO
        && m.expires.is_none_or(|t| t > now)
        && matches!(
            (kind, &m.media.kind),
            (FindKind::Voice, MediaKind::Voice) | (FindKind::Music, MediaKind::Music)
        )
}

// Only keep fields required for playback, expiry, filtering and display.
fn entry(m: &Message) -> Message {
    Message {
        chat: m.chat,
        id: m.id,
        author: m.author.clone(),
        sender: m.sender,
        text: m.text.clone(),
        time: m.time,
        outgoing: m.outgoing,
        protected: m.protected,
        edit_time: m.edit_time,
        attention: m.attention,
        thread: m.thread,
        expires: m.expires,
        media: Media {
            kind: m.media.kind.clone(),
            object_id: m.media.object_id,
            audio: m.media.audio.clone(),
            title: m.media.title.clone(),
            seconds: m.media.seconds,
            spoiler: m.media.spoiler,
            size: m.media.size,
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}
pub(super) fn track_name(m: &Message) -> &str {
    if m.media.kind == MediaKind::Voice && !m.author.is_empty() {
        &m.author
    } else {
        m.media.label()
    }
}

impl Playlist {
    pub(super) fn position(&self, id: MsgId) -> Option<usize> {
        self.items.binary_search_by_key(&id, |m| m.id).ok()
    }
    pub(super) fn selected(&self) -> Option<&Message> {
        self.items.get(self.position(self.current)?)
    }
    pub(super) fn neighbor(&self, forward: bool) -> Option<MsgId> {
        let i = self.position(self.current)?;
        let n = self.items.len();
        if n < 2 {
            return None;
        }
        let target = if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        };
        Some(self.items[target].id)
    }
    pub(super) fn continuation(&self) -> Option<MsgId> {
        let i = self.position(self.current)?;
        match self.after {
            After::Stop => None,
            After::Next => self.items.get(i + 1).map(|m| m.id),
            After::One => Some(self.current),
            After::All => self.neighbor(true).or(Some(self.current)),
        }
    }
    pub(super) fn filter(&mut self) {
        let q = self.query.trim().to_lowercase();
        self.visible.clear();
        self.visible
            .extend(self.items.iter().enumerate().filter_map(|(i, m)| {
                (q.is_empty()
                    || track_name(m).to_lowercase().contains(&q)
                    || m.author.to_lowercase().contains(&q))
                .then_some(i)
            }));
    }
    fn remove(&mut self, ids: &[MsgId]) {
        let old = self.items.len();
        self.items.retain(|m| !ids.contains(&m.id));
        if old != self.items.len() {
            self.filter();
        }
    }
    pub(super) fn can_append(&self) -> bool {
        self.more.is_some() && self.items.len() < CAP && self.thread.is_none()
    }
}

impl Sound {
    pub(in crate::ui::home) fn track_chat(&self) -> Option<ChatId> {
        Some(self.list.as_ref()?.chat)
    }
    pub(in crate::ui::home) fn track_query(&self) -> Option<Ticket> {
        self.list.as_ref()?.loading
    }
    pub(in crate::ui::home) fn expiring_tracks(
        &self,
    ) -> impl Iterator<Item = (ChatId, MsgId, i64)> + '_ {
        self.list
            .iter()
            .flat_map(|q| q.items.iter())
            .filter_map(|m| Some((m.chat, m.id, m.expires?)))
    }
    pub(in crate::ui::home) fn playing_track(&self, chat: ChatId, id: MsgId) -> Option<&Message> {
        self.list
            .as_ref()
            .filter(|p| p.chat == chat && p.current == id)?
            .selected()
    }
}

impl Desk {
    pub(in crate::ui::home) fn stop_audio(&mut self) {
        self.checkpoint(true);
        self.cinema = None;
        if let Some(ticket) = self.audio.track_query() {
            self.cancel_read(ticket);
        }
        if let Some(ticket) = self.audio.silence() {
            self.cancel_read(ticket);
        }
        self.audio.list = None;
        if matches!(self.sheet, Sheet::Playlist) {
            self.sheet = Sheet::None;
        }
    }
    pub(in crate::ui::home) fn track_edited(&mut self, m: &Message, prefs: &Prefs) {
        let Some(q) = self.audio.list.as_mut().filter(|q| q.chat == m.chat) else {
            return;
        };
        let Some(i) = q.position(m.id) else {
            return;
        };
        let old = &q.items[i];
        if old.edit_time > m.edit_time {
            return;
        }
        if !supported(m, q.kind, chrono::Utc::now().timestamp())
            || m.media.spoiler
            || self
                .chats
                .get(&m.chat)
                .is_none_or(|c| !self.local.accepts(m, c.kind, prefs))
            || old.media.audio.as_ref().map(|v| v.document)
                != m.media.audio.as_ref().map(|v| v.document)
        {
            self.remove_tracks(m.chat, &[m.id]);
            return;
        }
        q.items[i] = entry(m);
        q.filter();
        if q.current == m.id
            && let Some(playing) = &mut self.audio.output
        {
            playing.title = track_name(m).to_owned();
        }
        self.last_update = 0;
    }
    pub(in crate::ui::home) fn remove_tracks(&mut self, chat: ChatId, ids: &[MsgId]) {
        let Some(q) = self.audio.list.as_mut().filter(|q| q.chat == chat) else {
            return;
        };
        if ids.contains(&q.current) {
            self.stop_audio();
        } else {
            q.remove(ids);
        }
    }
    pub(super) fn build_tracks(&self, chat: ChatId, id: MsgId, prefs: &Prefs) -> Option<Playlist> {
        let c = self.chats.get(&chat)?;
        let history = self.histories.get(&chat)?;
        let source = history.get(id)?;
        let kind = match source.media.kind {
            MediaKind::Music => FindKind::Music,
            MediaKind::Voice => FindKind::Voice,
            _ => return None,
        };
        let now = chrono::Utc::now().timestamp();
        if prefs.streamer
            || !supported(source, kind, now)
            || !self.local.accepts(source, c.kind, prefs)
        {
            return None;
        }
        let thread = self
            .threads
            .current
            .as_ref()
            .filter(|v| v.chat == chat)
            .map(|v| v.top);
        let h = if history.visible().position(id).is_some() {
            history.visible()
        } else {
            history
        };
        let at = h.position(id)?;
        // Keep the cost of opening a track bounded even in a 100k history.
        let matches = |m: &Message| {
            m.chat == chat
                && supported(m, kind, now)
                && !m.media.spoiler
                && self.local.accepts(m, c.kind, prefs)
        };
        let lo = at.saturating_sub(2048);
        let mut items: Vec<_> = h
            .range(lo, at - lo)
            .rev()
            .filter(|m| matches(m))
            .take(CAP / 2)
            .map(entry)
            .collect();
        items.reverse();
        items.push(entry(source));
        items.extend(
            h.range(at + 1, 2048)
                .filter(|m| matches(m))
                .take(CAP - items.len())
                .map(entry),
        );
        let mut list = Playlist {
            chat,
            kind,
            current: id,
            items,
            after: After::Stop,
            query: String::new(),
            visible: Vec::new(),
            focus: true,
            loading: None,
            more: (thread.is_none() && !self.offline()).then_some(0),
            error: false,
            thread,
        };
        list.filter();
        Some(list)
    }
    pub(in crate::ui::home) fn listen(&mut self, chat: ChatId, id: MsgId, prefs: &Prefs) {
        if prefs.streamer {
            return;
        }
        if self.audio.playing_track(chat, id).is_none() {
            let Some(q) = self.build_tracks(chat, id, prefs) else {
                self.notify("Запись недоступна или больше 64 МБ");
                return;
            };
            self.stop_audio();
            self.audio.list = Some(q);
        }
        self.select_track(id, prefs);
    }
    pub(super) fn available_track(&self, id: MsgId, prefs: &Prefs) -> Option<&Message> {
        let list = self.audio.list.as_ref()?;
        let chat = list.chat;
        let item = list.items.get(list.position(id)?)?;
        let c = self.chats.get(&chat)?;
        let history = self.histories.get(&chat);
        if prefs.streamer || history.is_some_and(|h| h.deleted.contains(&id)) {
            return None;
        }
        let m = history
            .and_then(|h| h.get(id))
            .filter(|m| m.edit_time >= item.edit_time)
            .unwrap_or(item);
        (supported(m, list.kind, chrono::Utc::now().timestamp())
            && self.local.accepts(m, c.kind, prefs)
            && (!m.media.spoiler || item.media.spoiler))
            .then_some(m)
    }
    pub(super) fn select_track(&mut self, id: MsgId, prefs: &Prefs) {
        let Some(m) = self.available_track(id, prefs) else {
            self.notify("Эта запись уже недоступна");
            return;
        };
        let chat = m.chat;
        let document = m.media.audio.as_ref().map(|a| a.document);
        if let Some(p) = &self.audio.output
            && p.source == Some((chat, id))
        {
            p.player.toggle();
            return;
        }
        if self
            .audio
            .listening
            .is_some_and(|(src, _)| src == (chat, id))
        {
            return;
        }
        self.checkpoint(true);
        if let Some(ticket) = self.audio.silence() {
            self.cancel_read(ticket);
        }
        if let Some(q) = self.audio.list.as_mut() {
            q.current = id;
            q.focus = true;
        }
        let ticket = self.request(Request::Audio { chat, id, document });
        self.audio.listening = Some(((chat, id), ticket));
    }
    pub(super) fn finish_track(&mut self, prefs: &Prefs) {
        if self.obscured || prefs.streamer {
            return;
        }
        if let Some(id) = self.audio.list.as_ref().and_then(Playlist::continuation) {
            self.select_track(id, prefs);
        }
    }
    pub(super) fn fetch_tracks(&mut self) {
        let Some(q) = &self.audio.list else {
            return;
        };
        if !q.can_append() || q.loading.is_some() {
            return;
        }
        let spec = SearchSpec {
            chat: q.chat,
            kind: q.kind,
            before: q.more.unwrap_or(0),
            saved: None,
            tags: Vec::new(),
            query: String::new(),
            interval: (0, 0),
            from: None,
        };
        let ticket = self.request(Request::Find(spec));
        if let Some(q) = &mut self.audio.list {
            q.loading = Some(ticket);
            q.error = false;
        }
    }
    pub(in crate::ui::home) fn tracks_ready(
        &mut self,
        ticket: Ticket,
        spec: SearchSpec,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        let Some(list) = &mut self.audio.list else {
            return;
        };
        if list.loading != Some(ticket) || list.chat != spec.chat || list.kind != spec.kind {
            return;
        }
        list.loading = None;
        if prefs.streamer || self.obscured {
            return;
        }
        let Some(c) = self.chats.get(&list.chat) else {
            return;
        };
        let Ok(Reply::Found { rows, next }) = result else {
            list.error = true;
            return;
        };
        list.more = (next > 0 && (spec.before == 0 || next < spec.before)).then_some(next);
        let h = self.histories.get(&list.chat);
        let now = chrono::Utc::now().timestamp();
        let mut ids: HashSet<_> = list.items.iter().map(|m| m.id).collect();
        for m in &rows {
            if list.items.len() >= CAP {
                break;
            }
            if m.chat != list.chat
                || !spec.accepts(m.id, m.time)
                || !ids.insert(m.id)
                || h.is_some_and(|h| h.deleted.contains(&m.id))
            {
                continue;
            }
            let m = h
                .and_then(|h| h.get(m.id))
                .filter(|old| old.edit_time >= m.edit_time)
                .unwrap_or(m);
            if supported(m, list.kind, now)
                && !m.media.spoiler
                && self.local.accepts(m, c.kind, prefs)
            {
                list.items.push(entry(m));
            }
        }
        list.items.sort_unstable_by_key(|m| m.id);
        list.filter();
        list.focus = true;
        self.last_update = 0;
    }
}

impl Desk {
    pub(in crate::ui::home) fn sample_playlist(&mut self, chat: ChatId, prefs: &Prefs) {
        if !self.offline() {
            return;
        }
        self.select(chat);
        self.prepare_demo_note(chat);
        let Some(note) = self.audio.clip.take() else {
            return;
        };
        let now = chrono::Utc::now().timestamp();
        let h = self.histories.entry(chat).or_default();
        let base = h.last_remote().map_or(0, |m| m.id);
        for (index, title) in [
            "Первый свет",
            "На высоте",
            "Тёплый ветер",
            "Поезд на север",
            "В сумерках",
            "Тихий квартал",
            "Ночь у маяка",
            "До рассвета",
            "В пути",
        ]
        .iter()
        .enumerate()
        {
            let id = base + 1 + index as i32;
            let m = Message {
                chat,
                id,
                sender: self.me,
                author: "AyuRust · демозвук".into(),
                time: now - (9 - index as i64) * 220,
                outgoing: true,
                media: Media {
                    title: title.to_string(),
                    kind: MediaKind::Music,
                    seconds: Some(note.length_ms.div_ceil(1000)),
                    size: note.data.as_ref().len(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            };
            self.local_audio.insert((chat, id), note.data.clone());
            h.upsert(m);
        }
        self.audio.list = self.build_tracks(chat, base + 3, prefs);
        self.sheet = Sheet::Playlist;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CHAT: ChatId = 101;
    fn song(id: MsgId) -> Message {
        Message {
            chat: CHAT,
            id,
            sender: CHAT,
            author: "Автор".into(),
            time: 1111,
            media: Media {
                kind: MediaKind::Music,
                title: format!("track-{id}.mp3"),
                audio: Some(
                    AudioInfo {
                        document: i64::from(id),
                        name: format!("Хор — Песня {id}"),
                    }
                    .into(),
                ),
                seconds: Some(123),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
    }
    fn seed() -> (Desk, Prefs, Context) {
        let mut d = Desk::demo(&Options::parse(["--demo".to_owned()].into_iter()));
        d.select(CHAT);
        let mut h = History::default();
        for id in 10..=18 {
            let mut m = song(id);
            match id {
                11 => m.media.spoiler = true,
                12 => m.media.kind = MediaKind::Voice,
                13 => m.media.expiring = true,
                14 => m.expires = Some(1),
                15 => m.media.size = crate::sound::MAX_AUDIO + 1,
                _ => (),
            }
            h.upsert(m);
        }
        d.histories.insert(CHAT, h);
        d.local.hidden.insert((CHAT, 16));
        (d, Prefs::default(), Context::default())
    }
    #[test]
    fn timecode_requests_coalesce_and_stale_audio_cannot_consume_a_new_offset() {
        let (mut d, p, ctx) = seed();
        for id in [17, 18] {
            d.histories
                .get_mut(&CHAT)
                .unwrap()
                .update(id, |m| m.media.object_id = i64::from(id));
        }
        let mut cue = timecodes::Cue {
            id: 17,
            document: 17,
            ms: 61000,
        };
        d.play_cue(&ctx, CHAT, cue, &p);
        let first = d.audio.listening.unwrap().1;
        assert_eq!(d.audio.pending_cue, Some((first, cue)));
        cue.ms = 0;
        d.play_cue(&ctx, CHAT, cue, &p);
        assert_eq!(d.audio.pending_cue, Some((first, cue)));
        cue = timecodes::Cue {
            id: 18,
            document: 18,
            ms: 95000,
        };
        d.play_cue(&ctx, CHAT, cue, &p);
        let second = d.audio.listening.unwrap().1;
        assert_ne!(first, second);
        d.playback_ready(&ctx, CHAT, 17, first, Err("ignored".into()), &p);
        assert_eq!(d.audio.pending_cue, Some((second, cue)));
        d.remove_tracks(CHAT, &[18]);
        assert!(d.audio.listening.is_none() && d.audio.pending_cue.is_none());
    }
    #[test]
    fn queue_is_per_chat_per_kind_and_automatic_playback_requires_opt_in() {
        let (d, mut p, _) = seed();
        let mut q = d.build_tracks(CHAT, 17, &p).unwrap();
        assert_eq!(
            q.items.iter().map(|m| m.id).collect::<Vec<_>>(),
            [10, 17, 18]
        );
        assert_eq!(q.continuation(), None);
        assert_eq!(q.neighbor(false), Some(10));
        assert_eq!(q.neighbor(true), Some(18));
        q.query = "ПЕСНЯ 17".into();
        q.filter();
        assert_eq!(q.visible, [1]);
        q.after = After::Next;
        assert_eq!(q.continuation(), Some(18));
        q.current = 18;
        assert_eq!(q.continuation(), None);
        q.after = After::One;
        assert_eq!(q.continuation(), Some(18));
        q.after = After::All;
        assert_eq!(q.continuation(), Some(10));
        let voices = d.build_tracks(CHAT, 12, &p).unwrap();
        assert_eq!(voices.items.len(), 1);
        for id in [13, 14, 15, 16] {
            assert!(d.build_tracks(CHAT, id, &p).is_none());
        }
        p.streamer = true;
        assert!(d.build_tracks(CHAT, 10, &p).is_none());
    }
    #[test]
    fn replacing_or_deleting_a_track_cancels_all_of_its_pending_reads() {
        let (mut d, p, ctx) = seed();
        d.listen(CHAT, 17, &p);
        let first = d.audio.listening.unwrap().1;
        d.select_track(18, &p);
        let second = d.audio.listening.unwrap().1;
        assert_ne!(first, second);
        assert!(!d.queue.iter().any(|(t, _)| *t == first));
        d.playback_ready(&ctx, CHAT, 17, first, Err("stale".into()), &p);
        assert_eq!(d.audio.listening, Some(((CHAT, 18), second)));
        d.audio.list.as_mut().unwrap().more = Some(0);
        d.fetch_tracks();
        let list_ticket = d.audio.track_query().unwrap();
        let mut replacement = song(18);
        replacement.media.audio.clone_from(&song(100).media.audio);
        replacement.edit_time = Some(1200);
        d.event(Wire::Edited(Box::new(replacement)), &ctx, &p);
        assert!(!d.audio.has_bar());
        assert!(d.audio.list.is_none());
        assert!(
            !d.queue
                .iter()
                .any(|(t, _)| *t == second || *t == list_ticket)
        );
        d.listen(CHAT, 10, &p);
        assert!(d.audio.has_bar());
        d.event(Wire::Deleted(None, vec![10]), &ctx, &p);
        assert!(!d.audio.has_bar());
    }
    #[test]
    fn paged_music_does_not_replace_search_and_discards_expired_and_duplicate_items() {
        let (mut d, p, _) = seed();
        let mut list = d.build_tracks(CHAT, 10, &p).unwrap();
        list.more = Some(10);
        d.audio.list = Some(list);
        d.find.query = "Поиск отдельно".into();
        d.fetch_tracks();
        let (ticket, Request::Find(spec)) = d.queue.pop_back().unwrap() else {
            panic!()
        };
        let mut expired = song(4);
        expired.expires = Some(1);
        let mut foreign = song(2);
        foreign.chat = 201;
        let mut voice = song(3);
        voice.media.kind = MediaKind::Voice;
        d.tracks_ready(
            ticket,
            spec,
            Ok(Reply::Found {
                rows: vec![song(10), song(9), song(9), expired, voice, foreign],
                next: 2,
            }),
            &p,
        );
        let q = d.audio.list.as_ref().unwrap();
        assert_eq!(
            q.items.iter().map(|m| m.id).collect::<Vec<_>>(),
            [9, 10, 17, 18]
        );
        assert_eq!(q.more, Some(2));
        assert_eq!(d.find.query, "Поиск отдельно");
        d.select_track(9, &p);
        assert!(matches!(
            d.queue.back(),
            Some((
                _,
                Request::Audio {
                    chat: CHAT,
                    id: 9,
                    document: Some(9)
                }
            ))
        ));
    }
    #[test]
    fn expire_while_loading_and_streamer_both_clear_the_player() {
        let (mut d, mut p, ctx) = seed();
        d.listen(CHAT, 10, &p);
        let mut update = song(10);
        update.expires = Some(chrono::Utc::now().timestamp() - 1);
        d.event(Wire::Edited(Box::new(update)), &ctx, &p);
        assert!(d.audio.list.is_none());
        d.listen(CHAT, 17, &p);
        d.sheet = Sheet::Playlist;
        p.streamer = true;
        d.audio_tick(&ctx, &p, false);
        assert!(d.audio.list.is_none() && !d.audio.has_bar());
        assert!(matches!(d.sheet, Sheet::None));
    }
}
