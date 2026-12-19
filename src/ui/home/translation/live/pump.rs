use super::*;

impl Queue {
    pub(super) fn schedule(&mut self, window: Window, now: Instant) {
        if self.checked == Some(window) {
            return;
        }
        // A live channel can update faster than QUIET. Use the first
        // outstanding deadline so arrivals never starve the visible rows.
        self.ready.get_or_insert(now + QUIET);
        self.checked = Some(window);
    }
    fn cached(&mut self, key: Source) -> Option<Found> {
        let at = self.classified.iter().rposition(|item| item.0 == key)?;
        let current = self.classified.remove(at)?;
        self.classified.push_back(current);
        Some(current)
    }
    fn poll(&mut self) -> bool {
        let Some(job) = self.worker.as_mut().filter(|v| v.pending()) else {
            return true;
        };
        let found = match job.poll() {
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.worker = None;
                self.error = "Не удалось определить язык".into();
                return false;
            }
            Ok(found) => found,
        };
        self.ready.get_or_insert_with(Instant::now);
        self.classified.extend(found);
        let old = self.classified.len().saturating_sub(CLASSIFIED);
        self.classified.drain(..old);
        true
    }
    pub(super) fn eligible(
        &self,
        key: Source,
        lang: Option<Tag>,
        target: Tag,
        excluded: &HashSet<String>,
    ) -> bool {
        if self.noop.contains(&key) {
            return false;
        }
        match lang {
            Some(src) => src != target && !excluded.contains(src),
            // With exclusions, avoid translating ambiguous short messages.
            None => excluded.is_empty(),
        }
    }
    fn unchanged(&mut self, key: Source) {
        if self.noop.len() >= CLASSIFIED {
            self.noop.pop_front();
        }
        self.noop.push_back(key);
    }
}

impl Flow {
    fn examine(&mut self, d: &mut Desk, c: &Chat, prefs: &Prefs, height: f64, ctx: &Context) {
        if self.job.pending.is_some() || !self.job.error.is_empty() || !self.job.poll() {
            return;
        }
        let Some(history) = d.histories.get(&c.id).map(History::visible) else {
            return;
        };
        let translating = self.scope.target.is_some();
        if !translating && history.len() < 8 {
            if self.offer.take().is_some() {
                crate::ui::launch::request_animation(ctx)
            }
            self.job.checked = None;
            return;
        }
        let (first, last) = if translating {
            d.viewport.translation_span(height)
        } else {
            (0, 0)
        };
        let window = Window {
            revision: history.revision,
            visibility: d.viewport.visibility_revision,
            first,
            last,
        };
        let now = Instant::now();
        self.job.schedule(window, now);
        if translating && d.viewport.scroll.moving() {
            self.job.ready = Some(now + QUIET);
            ctx.request_repaint_after(QUIET);
            return;
        }
        let Some(when) = self.job.ready else { return };
        let when = when.max(self.job.wait.unwrap_or(when));
        if now < when {
            crate::ui::launch::request_after(ctx, when - now);
            return;
        }
        let allowed = |m: &&Message| {
            m.chat == c.id && supported_message(m) && d.local.accepts(m, c.kind, prefs)
        };
        let sources = if translating {
            d.viewport
                .translation_ids(height)
                .filter(|&id| !d.viewport.translation_shown(id))
                .filter_map(|id| history.get(id))
                .filter(allowed)
                .take(SAMPLE_SIZE)
                .collect::<Vec<_>>()
        } else {
            history
                .iter()
                .rev()
                .take(SAMPLE_SIZE * 3)
                .filter(allowed)
                .take(SAMPLE_SIZE)
                .collect::<Vec<_>>()
        };
        let mut missing = Vec::new();
        let mut candidates = Vec::with_capacity(sources.len());
        for m in sources {
            let key = (m.id, stamp(m));
            if let Some(found) = self.job.cached(key) {
                candidates.push(found);
            } else {
                missing.push(detect::sample(m));
            }
        }
        if !missing.is_empty() {
            if Job::start(&mut self.job.worker, missing, ctx).is_err() {
                self.job.error = "Не удалось запустить определение языка".into();
                crate::ui::launch::request_animation(ctx);
                return;
            }
            if !translating || candidates.is_empty() {
                return;
            }
        }
        self.job.ready = None;
        let Some(lang) = self.scope.target else {
            let hint = detect::suggestion(
                candidates.into_iter().map(|v| v.1),
                detect::system(),
                &d.local.translate_excluded,
            );
            if hint.is_some() && !self.inspected {
                d.info_for_translation(c.id);
                self.inspected = true;
            }
            if self.offer != hint {
                self.offer = hint;
                crate::ui::launch::request_animation(ctx)
            }
            return;
        };
        let items = candidates
            .into_iter()
            .filter(|&(k, src)| self.job.eligible(k, src, lang, &d.local.translate_excluded))
            .map(|(key, _)| key)
            .take(MAX_BATCH)
            .collect::<Vec<_>>();
        if items.is_empty() {
            return;
        }
        let ticket = d.request(Request::Translate {
            automatic: true,
            chat: c.id,
            ids: items.iter().map(|v| v.0).collect(),
            lang: lang.into(),
        });
        self.job.pending = Some(Batch { ticket, items });
        self.job.wait = Some(now + GAP);
        crate::ui::launch::request_animation(ctx)
    }
}

impl Desk {
    pub(in crate::ui::home) fn automatic_frame(
        &mut self,
        ctx: &Context,
        c: &Chat,
        prefs: &Prefs,
        height: f64,
    ) {
        let Some(scope) = self.conversation_scope(c, prefs) else {
            if self.tools.automatic.flow.is_some() {
                self.stop_automatic()
            }
            return;
        };
        if self
            .tools
            .automatic
            .flow
            .as_ref()
            .is_some_and(|v| v.scope != scope)
        {
            self.stop_automatic()
        }
        if !self.connected || height < 40. || self.sheet.open() || self.viewport.locating.is_some()
        {
            return;
        }
        let mut flow = self
            .tools
            .automatic
            .flow
            .take()
            .unwrap_or_else(|| Flow::new(scope));
        flow.examine(self, c, prefs, height, ctx);
        self.tools.automatic.flow = Some(flow);
    }
    pub(in crate::ui::home) fn automatic_result(
        &mut self,
        ticket: Ticket,
        reply: Result<Reply, String>,
        prefs: &Prefs,
        ctx: &Context,
    ) {
        self.translation_watch(prefs);
        let Some(flow) = self.tools.automatic.flow.as_mut() else {
            return;
        };
        let Some(lang) = flow.scope.target else {
            return;
        };
        if flow.job.pending.as_ref().is_none_or(|r| r.ticket != ticket) {
            return;
        }
        let Some(batch) = flow.job.pending.take() else {
            return;
        };
        let items = match reply {
            Ok(Reply::Translated(out)) if out.len() == batch.items.len() => out,
            error => {
                flow.job.error = error
                    .err()
                    .unwrap_or_else(|| "Telegram вернул неполный перевод".into());
                crate::ui::launch::request_animation(ctx);
                return;
            }
        };
        let chat = flow.scope.chat;
        let Some(c) = self.chats.get(&chat) else {
            return;
        };
        let Some(h) = self.histories.get(&chat).map(History::visible) else {
            return;
        };
        for (key, result) in batch.items.into_iter().zip(items) {
            let Some(m) = h.get(key.0) else { continue };
            if m.chat != chat
                || !supported_message(m)
                || !self.local.accepts(m, c.kind, prefs)
                || stamp(m) != key.1
            {
                continue;
            }
            if result.text.trim().is_empty()
                || result.text.trim() == m.text.trim()
                || result
                    .entities
                    .iter()
                    .any(|e| matches!(e.kind, EntityType::Spoiler))
            {
                flow.job.unchanged(key);
                continue;
            }
            self.viewport.store_translation(m, lang, result, true);
        }
        flow.job.ready = Some(Instant::now());
        crate::ui::launch::request_animation(ctx);
    }
}
