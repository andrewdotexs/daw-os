//! What the journal costs on the disk it is run on (step P2.2c).
//!
//! ```text
//! cargo run --release -p dawos-journal --example journal-speed [FOLDER]
//! ```
//!
//! It makes a project in FOLDER (the temporary folder of the machine
//! when none is given), with segments of 64 MiB as a real one, writes
//! to it and takes it away. The times that touch the disk are those of
//! that disk: on a development PC they say that the code works, not
//! what it will cost in the encrypted home of the 285K.

use std::path::PathBuf;
use std::time::Instant;

use dawos_journal::journal::{prepare_spare, Journal, Options, SEGMENT_BYTES};
use dawos_journal::record::Kind;

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let base = std::env::args()
        .nth(1)
        .map_or_else(std::env::temp_dir, PathBuf::from);
    let folder = base.join(format!("journal-speed-{}.dawos", std::process::id()));
    let project = dawos_model::sample::project(256, 16);
    let bytes = project.to_bytes();
    let options = Options::default();
    println!("in {}", base.display());

    let start = Instant::now();
    let mut journal = Journal::create(
        &folder,
        options.clone(),
        project.id,
        &project.name,
        project.rate(),
        &bytes,
    )?;
    println!(
        "a new project, its first segment made in place  {:>9.2} ms",
        ms(start)
    );

    let start = Instant::now();
    prepare_spare(&folder, SEGMENT_BYTES)?;
    println!(
        "a spare segment of 64 MiB                        {:>9.2} ms",
        ms(start)
    );

    // Records of 200 bytes, as a command with its changes may be.
    let body = [0x5A_u8; 200];
    let start = Instant::now();
    for revision in 1..=10_000 {
        journal.append(Kind::Commit, revision, &body)?;
    }
    let each = start.elapsed().as_nanos() / 10_000;
    let start = Instant::now();
    journal.sync()?;
    println!("a record written, not yet safe                   {each:>9} ns");
    println!(
        "ten thousand records made safe at once           {:>9.2} ms",
        ms(start)
    );

    let mut times: Vec<f64> = (10_001..=10_200)
        .map(|revision| {
            let start = Instant::now();
            journal.append(Kind::Commit, revision, &body)?;
            journal.sync()?;
            Ok(ms(start))
        })
        .collect::<Result<_, dawos_journal::journal::Error>>()?;
    times.sort_by(f64::total_cmp);
    println!(
        "a record written and made safe, 200 times        {:>9.2} ms the quickest, {:.2} the middle one, {:.2} the slowest",
        times[0], times[100], times[199]
    );

    let start = Instant::now();
    journal.checkpoint(10_200, &bytes, &project.name, project.rate())?;
    println!(
        "a restore point of {} bytes, spare ready     {:>9.2} ms",
        bytes.len(),
        ms(start)
    );
    let start = Instant::now();
    journal.checkpoint(10_200, &bytes, &project.name, project.rate())?;
    println!(
        "the same, no spare: the segment made in place    {:>9.2} ms",
        ms(start)
    );

    for revision in 10_201..=11_200 {
        journal.append(Kind::Commit, revision, &body)?;
    }
    journal.sync()?;
    drop(journal);
    let start = Instant::now();
    let (_, found) = Journal::open(&folder, options)?;
    println!(
        "the project opened: a restore point and {} records {:>7.2} ms",
        found.records.len(),
        ms(start)
    );
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
