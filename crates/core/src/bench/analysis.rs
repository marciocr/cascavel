//! Test analysis, ported from `linear_chart.py` and
//! `performance_chart.py`. Positions are normalized to -1..=1; velocity
//! comes out in RPM and acceleration in RPM/s.

use serde::{Deserialize, Serialize};

use super::signal::{Sample, Signal};

/// Raw data of a full test run: everything needed to analyze it again
/// (this is what the CSV export holds).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RawData {
    /// Lowest force level (0..=0x7fff) the user felt, from the first test.
    pub minimum_level: f64,
    pub linear_input: Vec<Sample>,
    pub linear_output: Vec<Sample>,
    pub step_input: Vec<Sample>,
    pub step_output: Vec<Sample>,
}

/// The numbers the Python app shows after a test.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Metrics {
    pub latency_ms: Option<f64>,
    pub max_velocity_rpm: f64,
    pub mean_accel: Option<f64>,
    pub mean_decel: f64,
    pub max_accel: f64,
    pub time_to_max_accel_ms: f64,
    pub max_decel: f64,
    pub time_to_max_decel_ms: f64,
    pub residual_decel: f64,
    pub estimated_snr_db: f64,
    pub minimum_level_percent: f64,
}

/// Series for the charts, thinned out for display.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Charts {
    pub linear_input: Vec<Sample>,
    pub linear_output: Vec<Sample>,
    pub step_input: Vec<Sample>,
    pub position: Vec<Sample>,
    pub position_smooth: Vec<Sample>,
    pub velocity: Vec<Sample>,
    pub velocity_smooth: Vec<Sample>,
    pub accel: Vec<Sample>,
    pub accel_smooth: Vec<Sample>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub metrics: Metrics,
    pub charts: Charts,
}

fn rpm_factor(wheel_range: f64) -> f64 {
    wheel_range / 2.0 * 60.0 / 360.0
}

fn max_abs(it: impl Iterator<Item = Sample>) -> f64 {
    it.map(|s| s.1.abs()).fold(0.0, f64::max)
}

/// Linearity test: input force vs. the peak speed it produced.
pub struct Linear {
    fixed_input: Vec<Sample>,
    linearity: Vec<Sample>,
}

impl Linear {
    pub fn new(input: &[Sample], output: &[Sample], wheel_range: f64) -> Self {
        let input = Signal::resampled_with_periods(input);
        let output = Signal::resampled(output);
        let fvel = output.filter(5).derive(rpm_factor(wheel_range)).filter(10);

        let fixed_input: Vec<Sample> = input.values.iter().map(|&(t, v)| (t, v.abs())).collect();

        let mut lin = vec![(0.0, 0.0)];
        if input.periods.len() > 2 {
            let mut t0 = input.periods[1].0;
            for &(t1, _) in &input.periods[2..] {
                let v = if t0 < t1 {
                    max_abs(fvel.slice(t0, t1))
                } else {
                    0.0
                };
                lin.push((t1, v));
                t0 = t1;
            }
        }
        // Scale the output to the input's range, as normalize() did.
        let max_in = max_abs(input.values.iter().copied());
        let max_out = max_abs(lin.iter().copied());
        let k = if max_out > 0.0 { max_in / max_out } else { 0.0 };
        let linearity = lin.into_iter().map(|(t, v)| (t, v * k)).collect();

        Self {
            fixed_input,
            linearity,
        }
    }
}

/// Step test: full force right, left, right, then release.
pub struct Step {
    input: Signal,
    pos: Signal,
    fpos: Signal,
    vel: Signal,
    fvel: Signal,
    acc: Signal,
    facc: Signal,
}

impl Step {
    pub fn new(input: &[Sample], output: &[Sample], wheel_range: f64) -> Self {
        let input = Signal::resampled_with_periods(input);
        let pos = Signal::resampled(output);
        let fpos = pos.filter(20);
        let vel = fpos.derive(rpm_factor(wheel_range));
        let fvel = vel.filter(15);
        let acc = fvel.derive(1.0);
        let facc = acc.filter(15);
        Self {
            input,
            pos,
            fpos,
            vel,
            fvel,
            acc,
            facc,
        }
    }

    /// Time from the first push until the wheel moves beyond the noise.
    pub fn latency(&self) -> Option<f64> {
        let noise = {
            let (a, b) = self.input.range(0, 1);
            self.pos.noise_level(a, b)
        };
        let (a, b) = self.input.range(1, 2);
        let v0 = self.pos.slice(a, b).next()?.1;
        self.pos
            .slice(a, b)
            .find(|&(_, v)| (v - v0).abs() > noise)
            .map(|(t, _)| t - a)
    }

    pub fn max_velocity(&self) -> f64 {
        let (a, b) = self.input.range(1, 2);
        max_abs(self.fvel.slice(a, b))
    }

    fn decel_window(&self) -> Option<(f64, f64)> {
        let t1 = self.input.period_start(2);
        let (a, b) = self.input.range(2, 3);
        let t2 = self.fvel.xzero_time(a, b, 0.0)?;
        (t1 < t2).then_some((t1, t2))
    }

    pub fn metrics(&self, minimum_level: f64) -> Metrics {
        let latency = self.latency();
        let (a1, b1) = self.input.range(1, 2);
        let max_velocity = self.max_velocity();

        let accel_peak = self.facc.abs_max(a1, b1);
        let mean_accel = latency.and_then(|lat| {
            self.fvel
                .slice(a1, b1)
                .find(|s| s.1.abs() >= max_velocity)
                .map(|(t, v)| v.abs() / (t - lat))
        });

        let (max_decel, time_to_max_decel, mean_decel) = match self.decel_window() {
            Some((t1, t2)) => {
                let peak = self.facc.abs_max(t1, t2);
                (
                    peak.map_or(0.0, |p| p.1.abs()),
                    peak.map_or(0.0, |p| p.0 - t1),
                    max_velocity / (t2 - t1),
                )
            }
            None => (0.0, 0.0, 0.0),
        };

        let residual_decel = {
            let t1 = self.input.period_start(4);
            let (a, b) = self.input.range(4, 5);
            let t2 = self
                .fvel
                .xzero_time(a, b, 0.0)
                .unwrap_or(self.input.period_start(5))
                .min(t1 + 0.2);
            let vals: Vec<f64> = self.facc.slice(t1, t2).map(|s| s.1).collect();
            if vals.is_empty() {
                0.0
            } else {
                (vals.iter().sum::<f64>() / vals.len() as f64).abs()
            }
        };

        Metrics {
            latency_ms: latency.map(|l| l * 1000.0),
            max_velocity_rpm: max_velocity,
            mean_accel,
            mean_decel,
            max_accel: accel_peak.map_or(0.0, |p| p.1.abs()),
            time_to_max_accel_ms: accel_peak.map_or(0.0, |p| (p.0 - a1) * 1000.0),
            max_decel,
            time_to_max_decel_ms: time_to_max_decel * 1000.0,
            residual_decel,
            estimated_snr_db: self.pos.estimated_snr(&self.fpos),
            minimum_level_percent: minimum_level * 100.0 / 32767.0,
        }
    }
}

/// Keeps about `max_points` samples, enough for a chart.
fn thin(values: &[Sample], max_points: usize) -> Vec<Sample> {
    let step = values.len().div_ceil(max_points.max(1)).max(1);
    let mut out: Vec<Sample> = values.iter().step_by(step).copied().collect();
    if let (Some(last), Some(kept)) = (values.last(), out.last()) {
        if kept != last {
            out.push(*last);
        }
    }
    out
}

/// Analyzes a run. `None` when the wheel didn't move in the step test,
/// which the Python app reports as "Steering wheel not responding".
pub fn analyze(raw: &RawData, wheel_range: f64) -> Option<Report> {
    let linear = Linear::new(&raw.linear_input, &raw.linear_output, wheel_range);
    let step = Step::new(&raw.step_input, &raw.step_output, wheel_range);
    let metrics = step.metrics(raw.minimum_level);
    metrics.latency_ms?;

    const N: usize = 1500;
    Some(Report {
        metrics,
        charts: Charts {
            linear_input: thin(&linear.fixed_input, N),
            linear_output: linear.linearity,
            step_input: thin(&step.input.values, N),
            position: thin(&step.pos.values, N),
            position_smooth: thin(&step.fpos.values, N),
            velocity: thin(&step.vel.values, N),
            velocity_smooth: thin(&step.fvel.values, N),
            accel: thin(&step.acc.values, N),
            accel_smooth: thin(&step.facc.values, N),
        },
    })
}

/// CSV in the Python app's format (`minimum_level`, `linear_data`,
/// `performance_data` blocks of `t_in,v_in,t_out,v_out`).
pub fn to_csv(raw: &RawData) -> String {
    let lin = Signal::resampled_with_periods(&raw.linear_input);
    let lout = Signal::resampled(&raw.linear_output);
    let sin = Signal::resampled_with_periods(&raw.step_input);
    let sout = Signal::resampled(&raw.step_output);
    let mut s = format!("minimum_level,{}\r\nlinear_data\r\n", raw.minimum_level);
    for (a, b) in lin.values.iter().zip(&lout.values) {
        s.push_str(&format!("{:.5},{:.5},{:.5},{:.5}\r\n", a.0, a.1, b.0, b.1));
    }
    s.push_str("performance_data\r\n");
    for (a, b) in sin.values.iter().zip(&sout.values) {
        s.push_str(&format!("{:.5},{:.5},{:.5},{:.5}\r\n", a.0, a.1, b.0, b.1));
    }
    s
}

/// Reads a CSV written by `to_csv` or by the Python app.
pub fn from_csv(text: &str) -> Result<RawData, String> {
    let mut raw = RawData::default();
    let mut block = 0;
    for (n, line) in text.lines().enumerate() {
        let cols: Vec<&str> = line.trim().split(',').collect();
        let first = cols[0];
        if first.is_empty() || first.starts_with('#') {
            continue;
        }
        match first {
            "minimum_level" => {
                raw.minimum_level = cols
                    .get(1)
                    .and_then(|v| v.parse().ok())
                    .ok_or(format!("line {}: bad minimum_level", n + 1))?
            }
            "linear_data" => block = 0,
            "performance_data" => block = 1,
            _ => {
                let nums: Vec<f64> = cols
                    .iter()
                    .take(4)
                    .map(|c| c.parse::<f64>())
                    .collect::<Result<_, _>>()
                    .map_err(|_| format!("line {}: expected 4 numbers", n + 1))?;
                if nums.len() < 4 {
                    return Err(format!("line {}: expected 4 numbers", n + 1));
                }
                let (i, o) = if block == 0 {
                    (&mut raw.linear_input, &mut raw.linear_output)
                } else {
                    (&mut raw.step_input, &mut raw.step_output)
                };
                i.push((nums[0], nums[1]));
                o.push((nums[2], nums[3]));
            }
        }
    }
    if raw.step_input.is_empty() {
        return Err("no performance_data in the file".into());
    }
    Ok(raw)
}
