//! What the model costs, on the machine it is run on (step P2.2b).
//!
//! ```text
//! cargo run --release -p dawos-model --example model-speed
//! ```
//!
//! Two projects made by rule: the reference session (256 tracks of 16
//! clips) and one with more clips than a song has (256 tracks of 200).
//! Every line is the best of several runs, which is what the code
//! costs when nothing else is in the way.

use std::hint::black_box;
use std::time::Instant;

use dawos_model::project::Project;
use dawos_model::sample;
use dawos_model::time::{TempoMap, TempoPoint};

/// The best time of `runs` runs of `work`, in nanoseconds.
fn best<T>(runs: u32, mut work: impl FnMut() -> T) -> u128 {
    (0..runs)
        .map(|_| {
            let start = Instant::now();
            black_box(work());
            start.elapsed().as_nanos()
        })
        .min()
        .unwrap_or(0)
}

fn project(tracks: usize, clips: usize) {
    let project = sample::project(tracks, clips);
    let bytes = project.to_bytes();
    let last_track = project.tracks[tracks - 1].id;
    let last_clip = project.tracks[tracks - 1].clips[clips - 1].id;
    println!(
        "project of {tracks} tracks of {clips} clips: {} bytes",
        bytes.len()
    );
    println!(
        "  copy                      {:>10} ns",
        best(200, || project.clone())
    );
    println!(
        "  copy and change a track   {:>10} ns",
        best(200, || {
            let mut new = project.clone();
            if let Some(track) = new.track_mut(last_track) {
                track.strip.gain_mdb = -1;
            }
            new
        })
    );
    println!(
        "  find the last clip        {:>10} ns",
        best(200, || project
            .track_of_clip(last_clip)
            .map(|track| track.id))
    );
    println!(
        "  check                     {:>10} ns",
        best(20, || project.check())
    );
    println!(
        "  to bytes                  {:>10} ns",
        best(20, || project.to_bytes())
    );
    println!(
        "  from bytes, with check    {:>10} ns",
        best(20, || Project::from_bytes(&bytes)
            .map(|project| project.tracks.len()))
    );
}

fn main() {
    project(256, 16);
    project(256, 200);

    // A map of a thousand changes of tempo, and a million conversions
    // at places spread along it.
    let points: Vec<TempoPoint> = (0..1000_i64)
        .map(|index| {
            TempoPoint::step(
                index * 61_441,
                400_000_000 + u64::try_from(index).unwrap_or(0) * 100_003,
            )
        })
        .collect();
    let Ok(map) = TempoMap::new(96_000, &points) else {
        return;
    };
    let ticks: Vec<i64> = (0..1_000_000_i64)
        .map(|index| (index * 7_919) % 61_441_000)
        .collect();
    let samples: Vec<u64> = ticks
        .iter()
        .filter_map(|tick| map.sample_of(*tick))
        .collect();
    let there = best(10, || {
        ticks
            .iter()
            .filter_map(|tick| map.sample_of(*tick))
            .sum::<u64>()
    });
    let back = best(10, || {
        samples
            .iter()
            .filter_map(|sample| map.tick_of(*sample))
            .sum::<i64>()
    });
    println!("tempo map of 1000 points, a million conversions");
    println!(
        "  tick to sample            {:>10} ns each",
        there / 1_000_000
    );
    println!(
        "  sample to tick            {:>10} ns each",
        back / 1_000_000
    );
}
