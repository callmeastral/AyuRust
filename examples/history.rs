//! Repeatable, offline timings for operations on the message index.
//! cargo run --release --locked --example history -- 100000
use ayurust::{history::History, model::Message};
use serde_json::{Value, json};
use std::{hint::black_box, time::Instant};

fn row(id: i32) -> Message {
    Message {
        id,
        chat: 1,
        sender: i64::from(id % 22) + 1,
        time: 1_750_000_000 + i64::from(id),
        text: "Встречаемся у моста в субботу. До встречи!".into(),
        author: "Александр".into(),
        ..Default::default()
    }
}

fn sample(count: usize, mut f: impl FnMut(usize)) -> Value {
    let mut times = Vec::with_capacity(count);
    for i in 0..count {
        let begin = Instant::now();
        f(i);
        times.push(begin.elapsed().as_nanos() as u64);
    }
    times.sort_unstable();
    let us = |i: usize| times[i] as f64 / 1000.;
    json!({"count":count,"p50_us":us(count/2),"p99_us":us(count*99/100),"max_us":us(count-1),"sum_ms":times.iter().sum::<u64>() as f64/1_000_000.})
}
fn main() {
    let n = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "100000".into())
        .parse::<usize>()
        .unwrap();
    assert!((10000..=500000).contains(&n) && n.is_multiple_of(100));
    // Even IDs leave room for one message between any pair. Use a fixed
    // sequence of indices to visit the same pages for every implementation.
    let mut seed = 123456789_u64;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 32) as usize % n
    };
    let keys = (0..60000).map(|_| next()).collect::<Vec<_>>();
    let mut h = History::default();
    let page = sample(n / 100, |i| {
        let end = n - i * 100;
        h.page(
            (end - 99..=end)
                .rev()
                .map(|id| row((id * 2) as i32))
                .collect(),
            end == 100,
            0,
        );
    });
    assert_eq!(h.len(), n);
    let lookup = sample(600, |i| {
        for j in &keys[i * 100..(i + 1) * 100] {
            let m = h.get((2 * j + 2) as i32).unwrap();
            black_box(m.text.len());
        }
    });
    let range = sample(2500, |i| {
        let total: usize = h.range(keys[i], 64).map(|m| m.text.len()).sum();
        black_box(total);
    });
    let scan = sample(30, |_| {
        let sum: usize = h
            .iter()
            .map(|m| m.text.len() + m.meta.album.is_some() as usize + m.reactions.len())
            .sum();
        black_box(sum);
    });
    let edit = sample(4000, |i| {
        let id = (keys[i] * 2 + 2) as i32;
        h.update(id, |m| {
            m.pinned = !m.pinned;
        });
    });
    let insert = sample(800, |i| {
        let id = (keys[i] * 2 + 1) as i32;
        h.upsert(row(id));
    });
    let remove = sample(800, |i| {
        let id = (keys[i] * 2 + 1) as i32;
        h.remove(&[id]);
    });
    assert_eq!(h.len(), n);
    let append = sample(1000, |i| {
        assert!(h.upsert(row((2 * n + i + 1) as i32)));
    });
    let remove_page = sample(25, |i| {
        let ids = (0..100)
            .map(|j| (keys[i * 100 + j] * 2 + 2) as i32)
            .collect::<Vec<_>>();
        h.remove(&ids);
    });
    assert!(h.iter().map(|m| m.id).is_sorted());
    println!(
        "{}",
        json!({"messages":n,"page100":page,"lookup100":lookup,"range64":range,"full_scan":scan,"edit":edit,"insert":insert,"remove":remove,"append":append,"remove100":remove_page,"remaining":h.len()})
    );
}
