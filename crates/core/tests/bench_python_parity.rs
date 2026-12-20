//! The Rust analysis must give the Python app's numbers. Expected values
//! come from running oversteer/linear_chart.py and performance_chart.py
//! on the same file (synthetic wheel data, 240° range).

use oversteer_core::bench;

fn close(a: f64, b: f64, what: &str) {
    assert!(
        (a - b).abs() <= 1e-6 * b.abs().max(1.0),
        "{what}: rust {a} != python {b}"
    );
}

#[test]
fn metrics_match_python() {
    let raw = bench::from_csv(include_str!("data/synthetic-240.csv")).unwrap();
    let m = bench::analyze(&raw, 240.0).unwrap().metrics;
    close(m.latency_ms.unwrap(), 41.99999999999999, "latency_ms");
    close(m.max_velocity_rpm, 43.22866666666682, "max_velocity_rpm");
    close(m.mean_accel.unwrap(), 129.81581581581625, "mean_accel");
    close(m.mean_decel, 242.85767790262267, "mean_decel");
    close(m.max_accel, 573.0666666666798, "max_accel");
    close(m.time_to_max_accel_ms, 261.0, "time_to_max_accel_ms");
    close(m.max_decel, 755.1111111111519, "max_decel");
    close(m.time_to_max_decel_ms, 117.0, "time_to_max_decel_ms");
    close(m.residual_decel, 38.10311111111235, "residual_decel");
    close(m.estimated_snr_db, 22.353382425387597, "estimated_snr_db");
    close(
        m.minimum_level_percent,
        0.9155552842799157,
        "minimum_level_percent",
    );
}

#[test]
fn linearity_matches_python() {
    let raw = bench::from_csv(include_str!("data/synthetic-240.csv")).unwrap();
    let report = bench::analyze(&raw, 240.0).unwrap();
    let expected: [f64; 51] = [
        0.0, 0.369546, 0.369435, 0.391585, 0.391028, 0.347952, 0.304653, 0.369435, 0.369546,
        0.434884, 0.456367, 0.347841, 0.326135, 0.347952, 0.456367, 0.565338, 0.478406, 0.608526,
        0.456367, 0.543633, 0.413068, 0.456367, 0.543411, 0.60886, 0.522039, 0.543299, 0.652159,
        0.630565, 0.673976, 0.696015, 0.696015, 0.738869, 0.826247, 0.630677, 0.630454, 0.913179,
        0.804207, 0.782502, 0.847395, 0.825913, 0.717386, 0.93455, 0.826247, 0.848063, 0.956812,
        0.847841, 0.935107, 0.91329, 0.934884, 0.978072, 1.0,
    ];
    let got: Vec<f64> = report.charts.linear_output.iter().map(|s| s.1).collect();
    assert_eq!(got.len(), expected.len());
    for (g, e) in got.iter().zip(expected) {
        close(*g, e, "linearity");
    }
}

#[test]
fn csv_round_trips() {
    let raw = bench::from_csv(include_str!("data/synthetic-240.csv")).unwrap();
    let again = bench::from_csv(&bench::to_csv(&raw)).unwrap();
    let a = bench::analyze(&raw, 240.0).unwrap().metrics;
    let b = bench::analyze(&again, 240.0).unwrap().metrics;
    close(a.max_velocity_rpm, b.max_velocity_rpm, "max velocity");
    close(a.latency_ms.unwrap(), b.latency_ms.unwrap(), "latency");
}
