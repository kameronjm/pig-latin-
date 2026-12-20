//! Performance check: 100 storeys of 10 x 10 bays must generate in under 2 s in release.
//! Run with: cargo test --release -p plumb-gen --test impl_perf -- --ignored --nocapture

use plumb_gen::{generate, GenOptions};
use std::time::Instant;

#[test]
#[ignore]
fn hundred_storeys_ten_by_ten_under_two_seconds() {
    let o = GenOptions {
        storeys: 100,
        bays_x: 10,
        bays_y: 10,
        ..GenOptions::default()
    };
    let start = Instant::now();
    let (text, summary) = generate(&o);
    let elapsed = start.elapsed();
    println!(
        "generated {} entities, {} bytes in {:.3} s",
        summary.entities,
        text.len(),
        elapsed.as_secs_f64()
    );
    assert_eq!(summary.columns, 100 * 121);
    assert_eq!(summary.beams, 100 * (10 * 11 + 10 * 11));
    assert!(
        elapsed.as_secs_f64() < 2.0,
        "took {:.3} s",
        elapsed.as_secs_f64()
    );
}
