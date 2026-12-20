//! Time series helpers, ported from `oversteer/signal.py`.
//! Samples are `(seconds, value)`.

pub type Sample = (f64, f64);

#[derive(Debug, Clone, Default)]
pub struct Signal {
    pub values: Vec<Sample>,
    /// Start of each constant stretch, plus the last sample (only when
    /// built with `with_periods`).
    pub periods: Vec<Sample>,
}

impl Signal {
    pub fn new(values: Vec<Sample>) -> Self {
        Self {
            values,
            periods: Vec::new(),
        }
    }

    /// Resamples to 1 ms steps, holding each value until the next sample.
    pub fn resampled(data: &[Sample]) -> Self {
        Self::new(resample(data))
    }

    /// Like `resampled`, also recording where the value changes.
    pub fn resampled_with_periods(data: &[Sample]) -> Self {
        let mut s = Self::resampled(data);
        s.periods = periods(&s.values);
        s
    }

    pub fn period_start(&self, n: usize) -> f64 {
        self.periods.get(n).map_or(f64::NAN, |p| p.0)
    }

    pub fn range(&self, p1: usize, p2: usize) -> (f64, f64) {
        (self.period_start(p1), self.period_start(p2))
    }

    /// Derivative, times `multiplier`; keeps the length (first value 0).
    pub fn derive(&self, multiplier: f64) -> Self {
        let mut out = Vec::with_capacity(self.values.len());
        out.push((0.0, 0.0));
        for w in self.values.windows(2) {
            let ((t0, v0), (t, v)) = (w[0], w[1]);
            out.push((t, (v - v0) * multiplier / (t - t0)));
        }
        if self.values.is_empty() {
            out.clear();
        }
        Self::new(out)
    }

    /// Moving average like `scipy.ndimage.uniform_filter1d(mode='nearest')`.
    pub fn filter(&self, size: usize) -> Self {
        let n = self.values.len();
        if n == 0 || size <= 1 {
            return self.clone();
        }
        let v: Vec<f64> = self.values.iter().map(|s| s.1).collect();
        let at = |i: isize| v[i.clamp(0, n as isize - 1) as usize];
        let left = (size / 2) as isize;
        let mut sum: f64 = (0..size as isize).map(|k| at(k - left)).sum();
        let mut out = Vec::with_capacity(n);
        for i in 0..n as isize {
            out.push((self.values[i as usize].0, sum / size as f64));
            sum += at(i + 1 + size as isize - 1 - left) - at(i - left);
        }
        Self::new(out)
    }

    /// Samples with `t1 <= t < t2`.
    pub fn slice(&self, t1: f64, t2: f64) -> impl Iterator<Item = Sample> + '_ {
        self.values
            .iter()
            .copied()
            .filter(move |s| t1 <= s.0 && s.0 < t2)
    }

    /// Largest distance from the mean in `[t1, t2)`.
    pub fn noise_level(&self, t1: f64, t2: f64) -> f64 {
        let (mut min, mut max, mut sum, mut n) = (1.0f64, -1.0f64, 0.0, 0usize);
        for (_, v) in self.slice(t1, t2) {
            sum += v;
            min = min.min(v);
            max = max.max(v);
            n += 1;
        }
        if n == 0 {
            return 0.0;
        }
        let mean = sum / n as f64;
        (mean - min).max(max - mean)
    }

    /// First time in `[t1, t2)` where `value + offset` reaches or crosses 0.
    pub fn xzero_time(&self, t1: f64, t2: f64, offset: f64) -> Option<f64> {
        let mut v0 = 0.0;
        for (t, v) in self.slice(t1, t2) {
            if v + offset == 0.0 || (v + offset) * v0 < 0.0 {
                return Some(t);
            }
            v0 = v + offset;
        }
        None
    }

    /// Signal-to-noise estimate in dB, taking `filtered` as the signal.
    pub fn estimated_snr(&self, filtered: &Signal) -> f64 {
        let (mut noise, mut signal) = (0.0, 0.0);
        let n = filtered.values.len().min(self.values.len());
        for i in 0..n {
            let v = filtered.values[i].1;
            noise += (v - self.values[i].1).powi(2);
            signal += v * v;
        }
        if noise == 0.0 || n == 0 {
            return 30.0;
        }
        10.0 * ((signal / n as f64).sqrt() / (noise / n as f64).sqrt()).log10()
    }

    /// `(t, v)` with the largest `|v|` in `[t1, t2)`.
    pub fn abs_max(&self, t1: f64, t2: f64) -> Option<Sample> {
        self.slice(t1, t2)
            .fold(None, |best: Option<Sample>, s| match best {
                Some(b) if b.1.abs() >= s.1.abs() => Some(b),
                _ => Some(s),
            })
    }
}

fn resample(data: &[Sample]) -> Vec<Sample> {
    let mut out = Vec::new();
    let (mut new_t, mut t0, mut v0) = (0i64, 0i64, 0.0);
    for &(t, v) in data {
        if t > 0.0 {
            new_t = (t * 1000.0).ceil() as i64;
            if new_t > t0 {
                for dt in 0..new_t - t0 {
                    out.push(((t0 + dt) as f64 / 1000.0, v0));
                }
            }
        }
        t0 = new_t;
        v0 = v;
    }
    out
}

fn periods(values: &[Sample]) -> Vec<Sample> {
    let Some(&first) = values.first() else {
        return Vec::new();
    };
    let mut out = vec![first];
    let (mut t0, mut v0) = first;
    let mut last = first;
    for &(t, v) in values {
        if v - v0 != 0.0 {
            out.push((t, v));
            v0 = v;
            t0 = t;
        }
        last = (t, v);
    }
    if last.0 != t0 {
        out.push(last);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_holds_values() {
        let s = Signal::resampled(&[(0.0, 0.0), (0.003, 1.0), (0.005, 2.0)]);
        assert_eq!(
            s.values,
            [
                (0.0, 0.0),
                (0.001, 0.0),
                (0.002, 0.0),
                (0.003, 1.0),
                (0.004, 1.0)
            ]
        );
    }

    #[test]
    fn filter_matches_scipy_nearest() {
        // scipy.ndimage.uniform_filter1d([1,2,3,4,5], 2, mode='nearest')
        // → [1, 1.5, 2.5, 3.5, 4.5]; size 3 → [1.333, 2, 3, 4, 4.667]
        let s = Signal::new((0..5).map(|i| (i as f64, i as f64 + 1.0)).collect());
        let f2: Vec<f64> = s.filter(2).values.iter().map(|v| v.1).collect();
        assert_eq!(f2, [1.0, 1.5, 2.5, 3.5, 4.5]);
        let f3: Vec<f64> = s
            .filter(3)
            .values
            .iter()
            .map(|v| (v.1 * 1000.0).round() / 1000.0)
            .collect();
        assert_eq!(f3, [1.333, 2.0, 3.0, 4.0, 4.667]);
    }

    #[test]
    fn periods_mark_changes_and_end() {
        let s =
            Signal::resampled_with_periods(&[(0.0, 0.0), (0.002, 1.0), (0.004, 0.0), (0.006, 0.0)]);
        let starts: Vec<f64> = s.periods.iter().map(|p| p.0).collect();
        assert_eq!(starts, [0.0, 0.002, 0.004, 0.005]);
    }
}
