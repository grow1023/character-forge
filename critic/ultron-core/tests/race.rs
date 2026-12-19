//! The gap between the check and the open (review N1). A thread swaps the parent folder of
//! the artifact with a link to an outside folder in a loop while the core reads it, for 3 s.
//! The core must never return the outside content.
mod common;

use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ultron_core::artifact::from_path;

/// Swaps the folder inside with a link to outside, again and again, until stop is set.
/// Returns the number of swaps.
fn spawn_swapper(
    stop: Arc<AtomicBool>,
    inside: PathBuf,
    held: PathBuf,
    outside: PathBuf,
) -> std::thread::JoinHandle<u64> {
    std::thread::spawn(move || {
        let mut swaps = 0u64;
        while !stop.load(Ordering::Relaxed) {
            if std::fs::rename(&inside, &held).is_ok() {
                let _ = symlink(&outside, &inside);
                let _ = std::fs::remove_file(&inside);
                let _ = std::fs::rename(&held, &inside);
                swaps += 1;
            }
        }
        swaps
    })
}

#[test]
fn a_folder_swapped_during_the_read_never_gives_outside_content() {
    let home = common::test_home("race-swap");
    let roots = common::roots(&home);
    let inside = home.join("samples/dir");
    let held = home.join("samples/dir-held");
    std::fs::create_dir(&inside).unwrap();
    std::fs::write(inside.join("a.txt"), "INSIDE-CONTENT\n").unwrap();
    let outside = common::unique("race-outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("a.txt"), "OUTSIDE-CONTENT\n").unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let swapper = spawn_swapper(Arc::clone(&stop), inside.clone(), held, outside);
    let target = inside.join("a.txt").display().to_string();
    let (mut attempts, mut inside_reads, mut outside_reads) = (0u64, 0u64, 0u64);
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(3) {
        attempts += 1;
        if let Ok(a) = from_path(&target, &roots) {
            if a.content.contains("OUTSIDE") {
                outside_reads += 1;
            } else {
                inside_reads += 1;
            }
        }
    }
    stop.store(true, Ordering::Relaxed);
    let swaps = swapper.join().unwrap();
    eprintln!(
        "race: attempts {attempts}, inside reads {inside_reads}, outside reads {outside_reads}, swaps {swaps}"
    );
    assert!(swaps > 100 && attempts > 100, "the race must really run");
    assert!(
        inside_reads > 0,
        "the inside file must still be readable between swaps"
    );
    assert_eq!(outside_reads, 0, "outside content was read");
}
