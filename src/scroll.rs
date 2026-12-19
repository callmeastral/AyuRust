//! The same controller is used by the dialog list, chat history and search.
//! Distances are in logical pixels, time is in seconds.
use std::ops::Range;

#[derive(Debug, Clone, Copy)]
pub struct Motion {
    pub smooth: bool,
    pub response_ms: f32,
    pub wheel_scale: f32,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            smooth: true,
            response_ms: 145.0,
            wheel_scale: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Scroll {
    position: f64,
    target: f64,
    velocity: f64,
    limit: f64,
}

impl Scroll {
    pub fn offset(&self) -> f64 {
        self.position
    }
    pub fn limit(&self) -> f64 {
        self.limit
    }
    pub fn remaining(&self) -> f64 {
        self.limit - self.position
    }
    pub fn at_end(&self) -> bool {
        self.remaining() < 1.0 && self.limit - self.target < 1.0
    }
    pub fn moving(&self) -> bool {
        self.position != self.target
    }

    pub fn resize(&mut self, content: f64, viewport: f64) {
        self.resize_shifted(content, viewport, 0.);
    }

    /// Move current and target offsets in the same coordinate change. Clamping
    /// them to a shorter history first would cancel wheel motion near the end.
    pub(crate) fn resize_shifted(&mut self, content: f64, viewport: f64, shift: f64) {
        self.limit = finite(content - viewport).max(0.);
        self.shift_anchor(shift);
    }

    pub fn shift_anchor(&mut self, pixels: f64) {
        self.position = (self.position + finite(pixels)).clamp(0., self.limit);
        self.target = (self.target + finite(pixels)).clamp(0., self.limit);
        if !self.moving() {
            self.velocity = 0.;
        }
    }

    pub fn jump(&mut self, offset: f64) {
        self.target = finite(offset).clamp(0., self.limit);
        self.position = self.target;
        self.velocity = 0.;
    }

    pub fn finish(&mut self) {
        self.jump(self.target);
    }

    /// Clamp the pending destination to keep a keyboard-selected row in view.
    /// Clamping the target also handles reversing direction during a smooth scroll.
    pub(crate) fn reveal_row(&mut self, row: usize, height: f64, viewport: f64, smooth: bool) {
        let y = row as f64 * height;
        let dest = self.target.clamp((y + height - viewport).min(y), y);
        self.seek(
            dest,
            smooth && (dest - self.position).abs() <= viewport * 2.,
        );
    }

    pub fn seek(&mut self, offset: f64, animate: bool) {
        if !animate {
            self.jump(offset);
            return;
        }
        self.target = finite(offset).clamp(0., self.limit);
        if (self.target - self.position) * self.velocity <= 0. {
            self.velocity = 0.;
        }
    }

    pub fn wheel(&mut self, pixels: f64, precision: bool, style: Motion) {
        let pixels = finite(pixels);
        if pixels == 0. {
            return;
        }
        // Trackpads already provide acceleration and inertia, use raw samples.
        if precision {
            self.jump(self.position + pixels);
            return;
        }
        let delta = pixels * finite(style.wheel_scale as f64).clamp(0.1, 6.);
        let base = if (self.target - self.position) * delta < 0. {
            self.velocity = 0.;
            self.position
        } else {
            self.target
        };
        self.seek(base + delta, style.smooth);
    }

    pub fn advance(&mut self, dt: f64, style: Motion) -> bool {
        if !self.moving() {
            return false;
        }
        let remaining = smooth_distance(self.target - self.position, &mut self.velocity, dt, style);
        self.position = (self.target - remaining).clamp(0., self.limit);
        self.moving()
    }
}

/// Distance still outstanding after a time step, shared between virtual
/// lists and panels whose final position is managed by egui.
pub(crate) fn smooth_distance(distance: f64, speed: &mut f64, dt: f64, style: Motion) -> f64 {
    if !style.smooth || !dt.is_finite() || dt >= 0.25 {
        *speed = 0.;
        return 0.;
    }
    if dt <= 0. {
        return distance;
    }
    // Exact critically damped spring. w*t = 5.834 reaches 98% of a step.
    let w = 5834. / finite(style.response_ms as f64).clamp(45., 450.);
    let b = *speed - w * distance;
    let decay = (-w * dt).exp();
    let next = (distance - b * dt) * decay;
    if next.abs() < 0.075 || next * distance <= 0. {
        *speed = 0.;
        return 0.;
    }
    *speed = (*speed - w * b * dt) * decay;
    next
}

fn finite(v: f64) -> f64 {
    if v.is_finite() { v } else { 0. }
}

/// Fenwick tree for variable-height virtual lists. Allows lazy, measured rows
/// to replace estimates without recalculating cumulative heights on every frame.
#[derive(Default, Clone)]
pub struct Rows {
    heights: Vec<f32>,
    sums: Vec<f64>,
}

impl Rows {
    pub fn fixed(count: usize, height: f32) -> Self {
        Self::from_heights(std::iter::repeat_n(height, count))
    }
    pub fn from_heights(heights: impl IntoIterator<Item = f32>) -> Self {
        let mut result = Self {
            heights: heights.into_iter().map(normalize).collect(),
            sums: Vec::new(),
        };
        result.rebuild();
        result
    }

    // Collapse contiguous stretches with memmove. Reuse the two existing
    // allocations, rebuilding only this side of the timeline.
    fn remove_sorted(&mut self, positions: &[usize]) {
        let Some(&first) = positions.first() else {
            return;
        };
        debug_assert!(positions.is_sorted_by(|a, b| a < b));
        debug_assert!(positions.last().unwrap() < &self.len());
        if first + positions.len() == self.len() {
            self.truncate(first);
            return;
        }
        let mut read = first;
        let mut write = first;
        for i in positions.iter().copied().chain(std::iter::once(self.len())) {
            if read < i {
                self.heights.copy_within(read..i, write);
                write += i - read;
            }
            read = i + 1;
        }
        self.truncate(write);
        self.rebuild();
    }
    fn rebuild(&mut self) {
        self.sums.clear();
        self.sums.resize(self.heights.len() + 1, 0.);
        for (i, h) in self.heights.iter().enumerate() {
            let index = i + 1;
            self.sums[index] += *h as f64;
            let parent = index + low_bit(index);
            if parent < self.sums.len() {
                self.sums[parent] += self.sums[index];
            }
        }
    }

    pub fn len(&self) -> usize {
        self.heights.len()
    }
    pub fn is_empty(&self) -> bool {
        self.heights.is_empty()
    }
    pub fn total(&self) -> f64 {
        self.start(self.len())
    }
    pub fn height(&self, index: usize) -> f32 {
        self.heights.get(index).copied().unwrap_or(0.)
    }
    pub fn start(&self, index: usize) -> f64 {
        let mut i = index.min(self.len());
        let mut result = 0.;
        while i > 0 {
            result += self.sums[i];
            i -= low_bit(i);
        }
        result
    }
    pub fn truncate(&mut self, len: usize) {
        self.heights.truncate(len);
        self.sums.truncate(len.saturating_add(1));
    }
    pub fn push(&mut self, h: f32) {
        if self.sums.is_empty() {
            self.sums.push(0.);
        }
        let h = normalize(h);
        let j = self.len() + 1;
        let parent_start = j - low_bit(j);
        let subtotal = self.total() - self.start(parent_start);
        self.heights.push(h);
        self.sums.push(subtotal + h as f64);
    }
    pub fn set(&mut self, i: usize, h: f32) -> f64 {
        let Some(old) = self.heights.get_mut(i) else {
            return 0.;
        };
        let h = normalize(h);
        let delta = (h - *old) as f64;
        if delta == 0. {
            return 0.;
        }
        *old = h;
        let mut j = i + 1;
        while j < self.sums.len() {
            self.sums[j] += delta;
            j += low_bit(j);
        }
        delta
    }
    pub fn row_at(&self, y: f64) -> usize {
        if self.is_empty() {
            return 0;
        }
        let mut bit = 1usize << self.len().ilog2();
        let mut i = 0;
        let mut rest = finite(y).max(0.);
        while bit != 0 {
            let candidate = i + bit;
            if candidate <= self.len() && self.sums[candidate] <= rest {
                i = candidate;
                rest -= self.sums[candidate];
            }
            bit >>= 1;
        }
        i.min(self.len() - 1)
    }
    pub fn visible(&self, top: f64, height: f64, overscan: usize) -> Range<usize> {
        if self.is_empty() || height <= 0. {
            return 0..0;
        }
        let first = self.row_at(top).saturating_sub(overscan);
        let last = self
            .row_at(top + height)
            .saturating_add(1)
            .saturating_add(overscan);
        first..last.min(self.len())
    }
}

fn normalize(h: f32) -> f32 {
    if h.is_finite() {
        h.clamp(1., 10_000_000.)
    } else {
        1.
    }
}
fn low_bit(i: usize) -> usize {
    i.isolate_lowest_one()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scroll() -> Scroll {
        let mut s = Scroll::default();
        s.resize(10_000., 720.);
        s.jump(500.);
        s
    }

    #[test]
    fn row_navigation_clamps_an_unfinished_wheel_and_jumps_over_large_gaps() {
        let mut s = scroll();
        s.seek(1500., true);
        s.reveal_row(12, 50., 720., true);
        s.finish();
        assert_eq!(s.offset(), 600.);
        s.reveal_row(150, 50., 720., true);
        assert!(!s.moving());
        assert_eq!(s.offset(), 6830.);
        s.reveal_row(155, 50., 23., false);
        assert_eq!(s.offset(), 7750.);
        s.reveal_row(0, 50., 720., true);
        assert_eq!(s.offset(), 0.);
    }
    #[test]
    fn frame_rates_match_after_one_tenth_second() {
        let mut values = Vec::new();
        for rate in [60., 90., 120., 144., 165., 240., 360., 500.] {
            let mut s = scroll();
            s.wheel(200., false, Motion::default());
            let mut t: f64 = 0.;
            while t < 0.1 {
                let dt = (1.0_f64 / rate).min(0.1 - t);
                assert!(s.advance(dt, Motion::default()));
                t += dt;
            }
            values.push(s.offset());
        }
        for pair in values.windows(2) {
            assert!((pair[0] - pair[1]).abs() < 1e-8);
        }
    }

    #[test]
    fn boundaries_direction_and_idle() {
        let mut s = scroll();
        let m = Motion::default();
        for _ in 0..100 {
            s.wheel(120., false, m);
        }
        s.advance(0.014, m);
        let here = s.offset();
        s.wheel(-120., false, m);
        assert!(s.advance(0.004, m));
        assert!(s.offset() < here);
        for _ in 0..200 {
            s.advance(0.004, m);
        }
        assert_eq!(s.offset(), here - 120.);
        assert!(!s.moving());
        s.wheel(20000., false, m);
        s.advance(1., m);
        assert!(s.at_end());
        s.resize(5., 9.);
        assert_eq!(s.offset(), 0.);
    }

    #[test]
    fn disable_mid_motion_and_trackpad() {
        let mut s = scroll();
        let m = Motion::default();
        s.wheel(70., false, m);
        s.advance(0.002, m);
        let off = Motion { smooth: false, ..m };
        assert!(!s.advance(0.001, off));
        assert_eq!(s.offset(), 570.);
        s.wheel(-19., false, off);
        assert_eq!(s.offset(), 551.);
        s.wheel(0.125, true, m);
        assert_eq!(s.offset(), 551.125);
        assert!(!s.moving());
    }

    #[test]
    fn measured_rows_and_anchor() {
        let mut rows = Rows::fixed(100_000, 50.);
        assert_eq!(rows.visible(50_000., 500., 1), 999..1012);
        let mut s = scroll();
        let old = rows.row_at(s.offset());
        let delta = rows.set(4, 99.);
        s.shift_anchor(delta);
        assert_eq!(old, rows.row_at(s.offset()));
        assert_eq!(rows.total(), 5_000_049.);
        assert_eq!(rows.row_at(249.), 4);
        assert_eq!(rows.row_at(299.), 5);
        assert_eq!(rows.row_at(rows.total()), 99_999);
    }

    #[test]
    fn append_and_update_match_linear_reference() {
        let mut rows = Rows::default();
        assert!(rows.visible(0., 100., 4).is_empty());
        let mut heights = Vec::new();
        for i in 1..=3581 {
            let h = (i * 13 % 151 + 1) as f32;
            rows.push(h);
            heights.push(h);
            if i % 5 == 0 {
                heights[i / 2] = 25.;
                rows.set(i / 2, 25.);
            }
        }
        let mut y = 0.;
        for (i, h) in heights.iter().enumerate() {
            assert_eq!(rows.start(i), y);
            assert_eq!(rows.row_at(y), i);
            y += *h as f64;
        }
        assert_eq!(rows.total(), y);
    }
}

/// A pair of Fenwick trees sharing one coordinate system. New history
/// pages grow in reverse order on the left; live arrivals grow on the right.
/// Old heights need no recomputation when either end grows.
#[derive(Default, Clone)]
pub struct HistoryRows {
    older: Rows,
    newer: Rows,
    skip: usize,
}
impl HistoryRows {
    pub fn from_heights(heights: impl IntoIterator<Item = f32>) -> Self {
        Self {
            newer: Rows::from_heights(heights),
            ..Default::default()
        }
    }
    pub fn len(&self) -> usize {
        self.older.len() + self.newer.len() - self.skip
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn total(&self) -> f64 {
        self.older.total() + self.newer.total() - self.newer.start(self.skip)
    }
    pub fn push(&mut self, h: f32) {
        self.newer.push(h);
    }
    pub fn push_front(&mut self, h: f32) {
        self.older.push(h);
    }

    pub(crate) fn remove_sorted(&mut self, positions: &[usize]) {
        let Some(&first) = positions.first() else {
            return;
        };
        debug_assert!(positions.is_sorted_by(|a, b| a < b));
        debug_assert!(positions.last().unwrap() < &self.len());
        if positions.len() == self.len() {
            *self = Self::default();
        } else if positions.last() == Some(&(positions.len() - 1)) {
            for _ in positions {
                self.pop_front();
            }
            // Discard skipped estimates periodically on long-running chats.
            if self.skip >= 4096 && self.skip >= self.newer.len() / 2 {
                self.newer.heights.drain(..self.skip);
                self.newer.rebuild();
                self.skip = 0;
            }
        } else if first + positions.len() == self.len() {
            self.truncate(first);
        } else {
            let edge = self.older.len();
            let split = positions.partition_point(|&i| i < edge);
            let older: Vec<_> = positions[..split]
                .iter()
                .rev()
                .map(|&i| edge - i - 1)
                .collect();
            let newer: Vec<_> = positions[split..]
                .iter()
                .map(|&i| i - edge + self.skip)
                .collect();
            self.older.remove_sorted(&older);
            self.newer.remove_sorted(&newer);
        }
    }
    pub fn pop_front(&mut self) {
        if !self.older.is_empty() {
            self.older.truncate(self.older.len() - 1);
        } else if self.skip < self.newer.len() {
            self.skip += 1;
        }
    }
    pub fn set(&mut self, i: usize, h: f32) -> f64 {
        if i < self.older.len() {
            self.older.set(self.older.len() - 1 - i, h)
        } else {
            self.newer.set(i - self.older.len() + self.skip, h)
        }
    }
    pub fn start(&self, i: usize) -> f64 {
        let n = self.older.len();
        if i < n {
            self.older.total() - self.older.start(n - i)
        } else {
            self.older.total() + self.newer.start(i.min(self.len()) - n + self.skip)
                - self.newer.start(self.skip)
        }
    }
    pub fn row_at(&self, y: f64) -> usize {
        let y = finite(y).max(0.);
        let edge = self.older.total();
        if y < edge {
            self.older.len() - 1 - self.older.row_at((edge - y).next_down())
        } else if self.newer.len() > self.skip {
            self.older.len() + self.newer.row_at(y - edge + self.newer.start(self.skip)) - self.skip
        } else {
            self.len().saturating_sub(1)
        }
    }
    pub fn truncate(&mut self, len: usize) {
        let n = self.older.len();
        if len >= n {
            self.newer.truncate(len - n + self.skip);
        } else {
            // A deletion within the prepended pages causes a suffix
            // rebuild. Retain the known heights before that point.
            *self = Self::from_heights((0..len).map(|i| self.older.height(n - 1 - i)));
        }
    }
    pub fn visible(&self, top: f64, height: f64, overscan: usize) -> Range<usize> {
        if self.is_empty() || height <= 0. {
            return 0..0;
        }
        let first = self.row_at(top).saturating_sub(overscan);
        let after = self
            .row_at(top + height)
            .saturating_add(1)
            .saturating_add(overscan);
        first..after.min(self.len())
    }
}

#[test]
fn two_ended_row_heights_keep_exact_boundaries_through_interleaved_ops() {
    let mut values = std::collections::VecDeque::new();
    let mut rows = HistoryRows::default();
    let mut rng = 19937_u32;
    let mut next = |bound| {
        rng = rng.wrapping_mul(1103515245).wrapping_add(12345);
        (rng >> 5) as usize % bound
    };
    for step in 0..8000 {
        let n = values.len();
        let h = next(4000) as f32 / 4. + 1.;
        match next(12) {
            0 if n > 0 => {
                let i = next(n);
                rows.set(i, h);
                values[i] = h;
            }
            1 if n > 0 => {
                values.pop_front();
                rows.pop_front();
            }
            2 if n > 100 => {
                let len = next(n);
                values.truncate(len);
                rows.truncate(len);
            }
            3..=7 => {
                values.push_front(h);
                rows.push_front(h);
            }
            _ => {
                values.push_back(h);
                rows.push(h);
            }
        }
        let mut pos = 0.;
        assert_eq!(rows.len(), values.len());
        for (i, &v) in values.iter().enumerate() {
            assert_eq!(rows.start(i), pos);
            assert_eq!(rows.row_at(pos), i, "step {step}");
            pos += f64::from(v);
            assert_eq!(rows.row_at(pos - 0.125), i);
        }
        assert_eq!(rows.total(), pos);
        assert_eq!(rows.start(rows.len()), pos);
        assert_eq!(rows.row_at(pos), rows.len().saturating_sub(1));
    }
}

#[test]
fn deleting_sorted_rows_preserves_both_sides_after_skips_and_compaction() {
    let mut model = Vec::new();
    let mut rows = HistoryRows::default();
    for i in 1..=7100 {
        let h = (1 + i % 27) as f32;
        model.push(h);
        rows.push(h);
    }
    let check = |r: &HistoryRows, m: &[f32]| {
        assert_eq!(r.len(), m.len());
        let mut y = 0.0;
        for (i, &h) in m.iter().enumerate() {
            assert_eq!(r.start(i), y);
            assert_eq!(r.row_at(y), i);
            y += h as f64;
            assert_eq!(r.row_at(y - 0.25), i);
        }
        assert_eq!(r.total(), y);
    };
    for n in [1000, 1000, 1000, 1000, 200, 90] {
        rows.remove_sorted(&(0..n).collect::<Vec<_>>());
        model.drain(..n);
        check(&rows, &model);
    }
    assert_eq!(rows.skip, 90);
    for i in 1..100 {
        let h = (1 + i % 13) as f32;
        model.insert(0, h);
        rows.push_front(h);
    }
    for positions in [
        vec![0, 2, 4, 17, 72, 98, 99, 102, 103, 201, 550, 2300],
        vec![0, 5, 26, 27, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 114],
        Vec::new(),
        vec![0, 1, 2],
        vec![150],
    ] {
        rows.remove_sorted(&positions);
        for &i in positions.iter().rev() {
            model.remove(i);
        }
        check(&rows, &model);
    }
    for keep in [1000, 50, 21, 0] {
        rows.remove_sorted(&(keep..model.len()).collect::<Vec<_>>());
        model.truncate(keep);
        check(&rows, &model);
    }
    rows.push(100.);
    check(&rows, &[100.]);
}

#[test]
fn shortening_history_does_not_stop_active_motion_towards_the_bottom() {
    let mut now = Scroll::default();
    now.resize(100_000., 800.);
    now.jump(98_990.);
    now.seek(99_195., true);
    now.advance(0.01, Motion::default());
    assert!(now.moving());
    let mut before = now;
    now.resize_shifted(88_000., 800., -12_000.);
    assert!(now.moving());
    assert_eq!(now.velocity, before.velocity);
    for _ in 0..45 {
        before.advance(1. / 240., Motion::default());
        now.advance(1. / 240., Motion::default());
        assert!((before.offset() - 12000. - now.offset()).abs() < 0.00001);
    }
}
