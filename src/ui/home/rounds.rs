//! Video-note controls. Opening the sheet never opens a device. Recording
//! and sending are distinct, and the destination is checked at both steps.
use super::*;
use crate::video::round::{self, Device, Note, Recorder, Source};
use std::sync::Arc;
mod panel;

pub(super) struct Studio {
    chat: ChatId,
    reply: ReplyTarget,
    topic: Option<MsgId>,
    demo: bool,
    sound: bool,
    mirror: bool,
    selected: Option<Device>,
    devices: Vec<Device>,
    looking: Option<mpsc::Receiver<anyhow::Result<Vec<Device>>>>,
    recording: Option<Recorder>,
    image: Option<TextureHandle>,
    note: Option<Arc<Note>>,
    nonce: i64,
    preview: Option<movies::Movie>,
    playing: bool,
    muted: bool,
    error: Option<String>,
}
impl Studio {
    fn new(chat: ChatId, reply: ReplyTarget, topic: Option<MsgId>, demo: bool) -> Self {
        Self {
            chat,
            reply,
            topic,
            demo,
            sound: true,
            mirror: false,
            selected: None,
            devices: Vec::new(),
            looking: None,
            recording: None,
            image: None,
            note: None,
            nonce: 0,
            preview: None,
            playing: false,
            muted: false,
            error: None,
        }
    }
    pub(super) fn matches(&self, id: i64) -> bool {
        self.nonce != 0 && self.nonce == id
    }
    fn reset(&mut self) {
        self.preview = None;
        self.playing = false;
        self.muted = false;
        self.image = None;
        self.note = None;
        self.recording = None;
        self.nonce = 0;
        self.error = None;
    }
    fn accept(&mut self, note: Note) {
        self.reset();
        self.sound = note.sound;
        self.note = Some(Arc::new(note));
        while self.nonce == 0 {
            self.nonce = rand::random();
        }
    }
    fn start(&mut self, ctx: &Context) {
        if self.recording.is_some() || self.note.is_some() || !ctx.input(|i| i.focused) {
            return;
        }
        self.reset();
        let src = if self.demo {
            Source::Demo
        } else {
            Source::Camera(self.selected.clone())
        };
        match Recorder::start(ctx, src, self.sound, self.mirror) {
            Ok(handle) => self.recording = Some(handle),
            Err(e) => self.error = Some(e.to_string()),
        }
        ctx.request_repaint();
    }
    fn devices(&mut self, ctx: &Context) {
        if self.demo || self.looking.is_some() || self.recording.is_some() {
            return;
        }
        self.error = None;
        self.devices.clear();
        match round::enumerate(ctx) {
            Ok(rx) => self.looking = Some(rx),
            Err(e) => self.error = Some(e.to_string()),
        }
    }
    fn update(&mut self, ctx: &Context) {
        if let Some(rx) = &self.looking {
            match rx.try_recv() {
                Ok(v) => {
                    self.looking = None;
                    match v {
                        Ok(items) => self.devices = items,
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.looking = None;
                    self.error = Some("Не удалось получить список камер".into());
                }
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        if !ctx.input(|i| i.focused) {
            if let Some(rec) = &self.recording {
                if rec.length() < 500 {
                    self.reset();
                    self.error = Some("Запись отменена при переключении окна".into());
                    return;
                }
                rec.finish();
            }
            self.playing = false;
        }
        let Some(rec) = &self.recording else {
            return;
        };
        if let Some(outcome) = rec.poll() {
            match outcome {
                Ok(note) => self.accept(note),
                Err(e) => {
                    self.reset();
                    self.error = Some(e.to_string());
                }
            }
            ctx.request_repaint();
            return;
        }
        if let Some(frame) = rec.take_frame() {
            match &mut self.image {
                Some(image) => image.set(frame, TextureOptions::LINEAR),
                None => {
                    self.image = Some(ctx.load_texture("round-live", frame, TextureOptions::LINEAR))
                }
            }
        }
        ctx.request_repaint_after_secs(0.1);
    }
}

impl Desk {
    pub(super) fn open_round(&mut self, chat: ChatId, prefs: &Prefs) {
        if self.in_call() {
            self.notify("Сначала завершите звонок");
            return;
        }
        if self.obscured
            || self.active != Some(chat)
            || prefs.streamer
            || !self.thread_writable(chat)
            || self.draft.edit.is_some()
            || self.draft.scheduled.is_some()
            || !self.check_posting(chat, Limit::Round, false)
        {
            return;
        }
        if self
            .pending
            .values()
            .chain(self.queue.iter().map(|(_, r)| r))
            .any(|r| matches!(r, Request::SendRound { .. }))
        {
            self.notify("Дождитесь отправки видеосообщения");
            return;
        }
        self.stop_audio();
        self.audio.reset_clip();
        let topic = self.threads.current.as_ref().map(|v| v.top);
        self.round = Some(Box::new(Studio::new(
            chat,
            self.reply_target(chat),
            topic,
            self.offline(),
        )));
        self.sheet = Sheet::RecordRound(chat);
    }
    pub(super) fn demo_round(&mut self) {
        if self.offline()
            && let Some(studio) = self.round.as_mut()
            && let Ok(note) = Note::demo()
        {
            studio.accept(note);
        }
    }
    fn can_use_studio(&self, s: &Studio, prefs: &Prefs) -> bool {
        !prefs.streamer
            && !self.obscured
            && s.demo == self.offline()
            && self.active == Some(s.chat)
            && self.thread_writable(s.chat)
            && self
                .chats
                .get(&s.chat)
                .is_some_and(|c| !c.denies(Limit::Round))
            && self.reply_target(s.chat) == s.reply
            && self.threads.current.as_ref().map(|v| v.top) == s.topic
            && self.draft.edit.is_none()
            && self.draft.scheduled.is_none()
    }
    fn round_ticket(&self, nonce: i64) -> Option<Ticket> {
        self.pending
            .iter()
            .map(|(&id, r)| (id, r))
            .chain(self.queue.iter().map(|(id, r)| (*id, r)))
            .find_map(|(ticket, r)| {
                matches!(r,Request::SendRound{nonce:id,..} if *id==nonce).then_some(ticket)
            })
    }
    fn submit_round(&mut self, studio: &mut Studio, prefs: &Prefs) {
        let Some(note) = studio.note.as_ref() else {
            return;
        };
        let chat = studio.chat;
        if !self.can_use_studio(studio, prefs)
            || !note.valid()
            || studio.nonce == 0
            || self.round_ticket(studio.nonce).is_some()
            || !self.check_posting(chat, Limit::Round, true)
        {
            return;
        }
        studio.preview = None;
        studio.playing = false;
        self.request(Request::SendRound {
            chat,
            note: note.clone(),
            reply: studio.reply.clone(),
            silent: prefs.silent || self.draft.silent,
            nonce: studio.nonce,
        });
    }
    pub(super) fn round_panel(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
    ) {
        let Some(mut studio) = self.round.take() else {
            self.sheet = Sheet::None;
            return;
        };
        if chat != studio.chat || !self.can_use_studio(&studio, prefs) {
            self.sheet = Sheet::None;
            if !prefs.streamer {
                self.notify("Чат, ответ или права отправки изменились");
            }
            return;
        }
        studio.update(ui.ctx());
        let title = &self.chats[&chat].title;
        let to = if let Some(v) = self.threads.current.as_ref() {
            format!("{title}   /   {}", v.title)
        } else {
            title.clone()
        };
        let sending = self.round_ticket(studio.nonce);
        let progress = sending.map(|id| self.progress.get(&id).copied().unwrap_or_default());
        match studio.draw(ui, r, t, &to, progress) {
            panel::Action::Send => self.submit_round(&mut studio, prefs),
            panel::Action::CancelUpload => {
                if let Some(ticket) = sending {
                    self.cancel_reads.push_back(ticket);
                }
            }
            panel::Action::None => (),
        }
        self.round = Some(studio);
    }
}

#[cfg(test)]
impl Studio {
    pub(super) fn ready(&self) -> Option<&Note> {
        self.note.as_deref()
    }
    pub(super) fn recording_ms(&self) -> Option<u32> {
        self.recording.as_ref().map(Recorder::length)
    }
}
