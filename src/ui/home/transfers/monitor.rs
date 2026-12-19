use super::*;
use crate::telegram::download::Source;

#[derive(Default)]
pub(in crate::ui::home) struct Panel {
    pub(super) recent: VecDeque<Finished>,
    rates: HashMap<Ticket, Rate>,
    demo: Option<f64>,
    replay: Option<crate::telegram::save_bench::Bench>,
}
pub(super) struct Finished {
    pub ticket: Ticket,
    pub path: PathBuf,
    pub source: Source,
    pub simulated: bool,
}
struct Rate {
    done: u64,
    time: Instant,
    speed: f64,
}
impl Rate {
    fn update(&mut self, done: u64, now: Instant) {
        let dt = now.saturating_duration_since(self.time).as_secs_f64();
        if dt >= 4. || self.done > done {
            self.speed = 0.;
        } else if dt < 0.32 {
            return;
        } else {
            let recent = (done - self.done) as f64 / dt;
            self.speed = if self.speed <= 0. {
                recent
            } else {
                self.speed + (recent - self.speed) * (1. - (-dt / 0.95).exp())
            };
        }
        self.time = now;
        self.done = done;
    }
    fn speed(&self, now: Instant) -> Option<u64> {
        (self.speed >= 1. && now.saturating_duration_since(self.time).as_secs_f64() < 3.)
            .then_some(self.speed.round() as u64)
    }
}
impl Panel {
    pub(in crate::ui::home) fn sample(&mut self, ticket: Ticket, done: u64) {
        let now = Instant::now();
        self.rates
            .entry(ticket)
            .or_insert(Rate {
                done,
                time: now,
                speed: 0.,
            })
            .update(done, now)
    }
    pub(in crate::ui::home) fn end(&mut self, ticket: Ticket) {
        self.rates.remove(&ticket);
    }
    pub(super) fn speed(&self, ticket: Ticket) -> Option<u64> {
        self.rates.get(&ticket)?.speed(Instant::now())
    }
    pub(super) fn complete(&mut self, ticket: Ticket, job: &Download) {
        self.recent.retain(|item| item.path != job.path());
        self.recent.push_front(Finished {
            ticket,
            path: job.path().to_owned(),
            source: job.source().clone(),
            simulated: job.simulated(),
        });
        self.recent.truncate(16);
    }
    pub(in crate::ui::home) fn clear_recent(&mut self) {
        self.recent.clear()
    }
}

impl Desk {
    pub(in crate::ui::home) fn demo_downloads(&mut self) {
        if !self.offline() || self.has_saves() {
            return;
        }
        self.downloads.demo = Some(-1.);
        const MB: u64 = 1024 * 1024;
        for (i, (label, kind, total, done, phase)) in [
            (
                "Тропа к озеру.mp4",
                MediaKind::Video,
                462,
                178,
                Phase::Running,
            ),
            (
                "Городские зарисовки.zip",
                MediaKind::File,
                91,
                53,
                Phase::Paused,
            ),
            (
                "Вечерний плейлист.flac",
                MediaKind::Music,
                64,
                28,
                Phase::Interrupted,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            self.next_ticket += 1;
            let ticket = self.next_ticket;
            let source = Source {
                chat: 101,
                id: 250 + i as i32,
                object: 7100 + i as i64,
                kind,
                bytes: total * MB,
            };
            let task = Download::demo(label, source);
            task.transition(Phase::Queued, phase);
            self.pending.insert(ticket, Request::Save(task));
            self.progress.insert(ticket, (done * MB, total * MB));
            self.downloads.rates.insert(
                ticket,
                Rate {
                    done: done * MB,
                    time: Instant::now(),
                    speed: if i == 0 { 9.5 * MB as f64 } else { 0. },
                },
            );
        }
    }
    pub(in crate::ui::home) fn transfer_tick(&mut self, ctx: &Context, prefs: &Prefs) {
        if prefs.streamer {
            self.downloads.clear_recent();
        }
        let Some(previous) = self.downloads.demo else {
            return;
        };
        if !self.offline() {
            return;
        }
        let now = ctx.input(|i| i.time);
        let dt = if previous < 0. {
            0.
        } else {
            (now - previous).clamp(0., 0.3)
        };
        self.downloads.demo = Some(now);
        let mut done = Vec::new();
        let mut active = false;
        for (&ticket, req) in &self.pending {
            let Request::Save(task) = req else { continue };
            if !task.simulated() {
                continue;
            }
            task.transition(Phase::Queued, Phase::Running);
            match task.phase() {
                Phase::Cancelled => {
                    done.push((ticket, false));
                }
                Phase::Running => {
                    active = true;
                    let (value, total) = self
                        .progress
                        .entry(ticket)
                        .or_insert((0, task.source().bytes));
                    *value = (*value + (dt * 9.5 * 1048576.) as u64).min(*total);
                    self.downloads.sample(ticket, *value);
                    if *value == *total && task.transition(Phase::Running, Phase::Finalizing) {
                        done.push((ticket, true));
                    }
                }
                _ => (),
            }
        }
        for (ticket, saved) in done {
            self.progress.remove(&ticket);
            self.downloads.end(ticket);
            if let Some(Request::Save(job)) = self.pending.remove(&ticket)
                && saved
                && !prefs.streamer
            {
                self.downloads.complete(ticket, &job)
            }
        }
        if active {
            ctx.request_repaint_after_secs(0.12);
        }
        if !self.has_saves() {
            self.downloads.demo = None
        }
    }
}
impl Desk {
    pub(in crate::ui::home) fn bench_saves(&mut self, perf: &Perf) {
        use crate::telegram::save_bench::{Bench, Sample, TOTAL};
        let replay = self.downloads.replay.get_or_insert_with(Bench::start);
        while let Ok(event) = replay.events.try_recv() {
            let [bytes, samples, _, _] = perf.download.get();
            match event {
                Sample::Start(task) => {
                    self.next_ticket += 1;
                    replay.ticket = Some(self.next_ticket);
                    replay.task = Some(task.clone());
                    self.pending.insert(self.next_ticket, Request::Save(task));
                }
                Sample::Progress(done) => {
                    if let Some(ticket) = replay.ticket {
                        self.progress.insert(ticket, (done, TOTAL));
                        perf.download.set([done, samples + 1, 0, 0]);
                    }
                }
                Sample::End { ok, millis } => {
                    if let Some(ticket) = replay.ticket.take() {
                        self.pending.remove(&ticket);
                        self.progress.remove(&ticket);
                    }
                    replay.task = None;
                    perf.download.set([bytes, samples, u64::from(ok), millis]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn speed_is_smoothed_and_pausing_does_not_create_an_impossible_eta() {
        let time = Instant::now();
        let mut rate = Rate {
            time,
            done: 0,
            speed: 0.,
        };
        let later = |ms| time + Duration::from_millis(ms);
        rate.update(500, later(500));
        assert_eq!(rate.speed(later(500)), Some(1000));
        rate.update(1500, later(1000));
        assert!(matches!(rate.speed(later(1200)), Some(1001..=1999)));
        assert_eq!(rate.speed(later(6000)), None);
        rate.update(1800, later(7000));
        assert_eq!(rate.speed(later(7000)), None);
        rate.update(200, later(7200));
        assert_eq!(rate.speed(later(7200)), None);
    }
}
