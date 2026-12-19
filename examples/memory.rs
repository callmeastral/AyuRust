//! Isolated heap accounting for synthetic histories. Run with
//! cargo run --locked --release --example memory -- 100000
//! The allocator in this example is never linked into the client.
//! Counts requested bytes, not allocator overhead, committed pages or GPU memory.
use ayurust::{
    history::History,
    model::{Chat, Entity, EntityType, Media, MediaKind, Message, Reaction},
};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    hint::black_box,
    mem::size_of,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::Instant,
};

struct Measured;
#[global_allocator]
static ALLOCATOR: Measured = Measured;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static CALLS: AtomicUsize = AtomicUsize::new(0);
fn add(size: usize) {
    let after = LIVE.fetch_add(size, Relaxed).wrapping_add(size);
    CALLS.fetch_add(1, Relaxed);
    PEAK.fetch_max(after, Relaxed);
}
// SAFETY: Forward each request, pointer and layout unchanged to System.
// Bookkeeping is allocation-free. Only successful operations alter the balance.
unsafe impl GlobalAlloc for Measured {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            add(layout.size())
        }
        ptr
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            add(layout.size())
        }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let new = unsafe { System.realloc(ptr, layout, size) };
        if !new.is_null() {
            LIVE.fetch_sub(layout.size(), Relaxed);
            add(size);
        }
        new
    }
}

fn sample(id: i32, kind: &str) -> Message {
    let mut msg = Message {
        id,
        chat: -1_000_000_000_401,
        sender: i64::from(id % 16) + 1,
        author: "Александр".into(),
        text: "Встречаемся у моста в субботу. До встречи!".into(),
        time: 1_750_000_000 + i64::from(id),
        outgoing: id % 4 == 0,
        ..Default::default()
    };
    if kind != "plain" {
        if id % 7 == 0 {
            msg.reply = Some(id - 1);
        }
        if id % 11 == 0 {
            msg.edit_time = Some(msg.time + 1);
        }
        if id % 8 == 0 || kind == "formatted" {
            msg.entities = Box::new([Entity {
                start: 0,
                end: 22,
                kind: EntityType::Bold,
            }]);
        }
        if id % 13 == 0 || kind == "formatted" {
            msg.reactions = Box::new([Reaction {
                key: "❤".into(),
                count: 41,
                order: None,
            }]);
        }
        if id % 9 == 0 || kind == "media" {
            msg.media = Media {
                kind: MediaKind::Photo,
                object_id: id.into(),
                resolution: [1600, 900],
                ..Default::default()
            }
            .into();
        }
        if kind == "sparse" || kind == "forwarded" {
            if id % 17 == 0 || kind == "forwarded" {
                msg.forward = "Записки путешественника".into();
            }
            if id % 23 == 0 {
                msg.meta.via_bot = Some(22);
            }
            if id % 29 == 0 {
                msg.meta.album = Some(i64::from(id / 3));
            }
        }
        if kind == "temporary" {
            msg.expires = Some(msg.time + 86400);
        }
        if kind == "channel" || kind == "formatted" {
            msg.outgoing = false;
            msg.views = Some(id);
            msg.comments = true;
            msg.replies = Some(id / 7);
        }
    }
    msg
}

fn inspect(count: i32, kind: &str) {
    let baseline = LIVE.load(Relaxed);
    PEAK.store(baseline, Relaxed);
    let before = CALLS.load(Relaxed);
    let start = Instant::now();
    let mut history = History::default();
    // Typical older-page insertion at the front. This also captures temporary
    // page buffers without manufacturing a contiguous copy of the full history.
    let mut end = count;
    while end > 0 {
        let begin = (end - 99).max(1);
        history.page(
            (begin..=end).rev().map(|id| sample(id, kind)).collect(),
            begin == 1,
            0,
        );
        end = begin - 1;
    }
    let ms = start.elapsed().as_secs_f64() * 1000.;
    assert_eq!(history.len(), count as usize);
    let live = LIVE.load(Relaxed).saturating_sub(baseline);
    let peak = PEAK.load(Relaxed).saturating_sub(baseline);
    let calls = CALLS.load(Relaxed) - before;
    let copy = Instant::now();
    let duplicate: Vec<_> = history.iter().step_by(10).cloned().collect();
    let copy_ms = copy.elapsed().as_secs_f64() * 1000.;
    let copied = LIVE.load(Relaxed).saturating_sub(live + baseline);
    let reads = Instant::now();
    let checksum: u64 = history
        .iter()
        .map(|m| {
            m.text.len() as u64
                + m.entities.len() as u64
                + m.reactions.len() as u64
                + m.views.unwrap_or(0) as u64
                + u64::from(m.media.kind == MediaKind::Photo)
                + u64::from(m.reply.is_some())
                + u64::from(m.expires.is_some())
                + u64::from(m.meta.via_bot.is_some())
                + u64::from(m.meta.album.is_some())
                + m.forward.len() as u64
        })
        .sum();
    let read_ms = reads.elapsed().as_secs_f64() * 1000.;
    black_box((&history, &duplicate));
    drop((duplicate, history));
    let remaining = LIVE.load(Relaxed).saturating_sub(baseline);
    println!(
        "{}",
        serde_json::json!({
            "case":kind,"messages":count,"inline_bytes":size_of::<Message>(),
            "live_bytes":live,"peak_bytes":peak,"allocations":calls,
            "after_drop":remaining,"clone_tenth_bytes":copied,
            "build_ms":ms,"read_ms":read_ms,"clone_ms":copy_ms,"checksum":checksum
        })
    );
}

fn main() {
    let Some(n) = std::env::args().nth(1) else {
        println!(
            "Message {} Media {} Chat {} Entity {} Reaction {}",
            size_of::<Message>(),
            size_of::<Media>(),
            size_of::<Chat>(),
            size_of::<Entity>(),
            size_of::<Reaction>()
        );
        return;
    };
    let n = n.parse::<i32>().expect("expected a message count");
    assert!((1..=500_000).contains(&n));
    let warmup = sample(1, "plain");
    black_box((&warmup.media.kind, &warmup.forward));
    drop(warmup);
    for kind in [
        "plain",
        "mixed",
        "channel",
        "formatted",
        "media",
        "sparse",
        "temporary",
        "forwarded",
    ] {
        inspect(n, kind);
    }
}
