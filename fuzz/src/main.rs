//! Windows-native & Linux-compatible LibAFL in-process coverage-guided fuzzer for `rs-explorer`.
//!
//! Usage:
//!   cargo run --release --manifest-path fuzz/Cargo.toml -- --target all --seconds 30
//!   cargo run --release --manifest-path fuzz/Cargo.toml -- --target all --corpus-only

mod targets;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use libafl::corpus::{Corpus, InMemoryCorpus, OnDiskCorpus};
use libafl::events::SimpleEventManager;
use libafl::executors::{ExitKind, InProcessExecutor};
use libafl::feedbacks::{CrashFeedback, MaxMapFeedback};
use libafl::fuzzer::{Evaluator, Fuzzer, StdFuzzer};
use libafl::inputs::{BytesInput, HasTargetBytes};
use libafl::monitors::SimpleMonitor;
use libafl::mutators::{HavocScheduledMutator, havoc_mutations};
use libafl::observers::StdMapObserver;
use libafl::schedulers::QueueScheduler;
use libafl::stages::StdMutationalStage;
use libafl::state::{HasCorpus, HasSolutions, StdState};
use libafl_bolts::rands::StdRand;
use libafl_bolts::tuples::tuple_list;

use targets::{COVERAGE_MAP_SIZE, FuzzTarget, run_target};

/// Coverage signal map observed by LibAFL's `StdMapObserver` during each in-process iteration.
static mut FUZZ_COV_MAP: [u8; COVERAGE_MAP_SIZE] = [0; COVERAGE_MAP_SIZE];

struct CliArgs {
    target: FuzzTarget,
    seconds: u64,
    corpus_only: bool,
    corpus_dir: PathBuf,
    crashes_dir: PathBuf,
}

fn parse_args() -> Result<CliArgs, String> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut target = FuzzTarget::All;
    let mut seconds = 15u64;
    let mut corpus_only = false;
    let mut corpus_dir = manifest_dir.join("corpus");
    let mut crashes_dir = manifest_dir.join("crashes");

    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--target" => {
                let v = it.next().ok_or("--target requires a value")?;
                target = FuzzTarget::parse(&v)?;
            }
            "--seconds" => {
                let v = it.next().ok_or("--seconds requires a numeric value")?;
                seconds = v
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --seconds value: {v}"))?;
            }
            "--corpus-only" => corpus_only = true,
            "--corpus-dir" => {
                corpus_dir = PathBuf::from(it.next().ok_or("--corpus-dir requires a path")?);
            }
            "--crashes-dir" => {
                crashes_dir = PathBuf::from(it.next().ok_or("--crashes-dir requires a path")?);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(CliArgs {
        target,
        seconds,
        corpus_only,
        corpus_dir,
        crashes_dir,
    })
}

fn load_seed_files(dir: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let entries = std::fs::read_dir(dir)
        .map_err(|e| format!("failed to read corpus directory `{}`: {e}", dir.display()))?;
    let mut seeds = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("failed to enumerate corpus entry: {e}"))?;
        let path = entry.path();
        if path.is_file() {
            let bytes = std::fs::read(&path)
                .map_err(|e| format!("failed to read seed file `{}`: {e}", path.display()))?;
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            seeds.push((name, bytes));
        }
    }
    if seeds.is_empty() {
        return Err(format!(
            "corpus directory `{}` contains zero seed files",
            dir.display()
        ));
    }
    seeds.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(seeds)
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("rs-explorer-fuzz argument error: {e}");
            std::process::exit(2);
        }
    };

    let seeds = match load_seed_files(&args.corpus_dir) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("rs-explorer-fuzz corpus error: {e}");
            std::process::exit(1);
        }
    };
    let _ = std::fs::create_dir_all(&args.crashes_dir);

    // Phase 1: Deterministic seed corpus replay (always runs first so CI verifies every regression seed).
    let mut cov_replay = [0u8; COVERAGE_MAP_SIZE];
    for (name, data) in &seeds {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_target(args.target, data, &mut cov_replay);
        }));
        if res.is_err() {
            eprintln!("CRASH during seed corpus replay on seed `{name}`!");
            std::process::exit(1);
        }
    }
    let replay_edges = cov_replay.iter().filter(|&&b| b > 0).count();
    println!(
        "[libafl-fuzz] Seed corpus replay PASSED ({} seeds, {replay_edges} edges hit, target={:?})",
        seeds.len(),
        args.target
    );
    if args.corpus_only || args.seconds == 0 {
        return;
    }

    // Phase 2: Real LibAFL coverage-guided havoc mutation fuzzing natively on Windows/Linux.
    let target = args.target;
    let mut harness = |input: &BytesInput| {
        let target_bytes = input.target_bytes();
        let slice: &[u8] = &target_bytes;
        // SAFETY: Single-threaded `InProcessExecutor` has exclusive mutable access to `FUZZ_COV_MAP`
        // for the duration of this harness invocation; LibAFL reads the observer strictly after return.
        let cov_slice = unsafe {
            let ptr = std::ptr::addr_of_mut!(FUZZ_COV_MAP);
            (*ptr).fill(0);
            &mut *ptr
        };
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_target(target, slice, cov_slice);
        })) {
            Ok(()) => ExitKind::Ok,
            Err(_) => ExitKind::Crash,
        }
    };

    // SAFETY: `FUZZ_COV_MAP` is a `'static` fixed-size `[u8; COVERAGE_MAP_SIZE]` buffer accessed
    // sequentially by the single-threaded LibAFL `InProcessExecutor` and `StdMapObserver`.
    let observer = unsafe {
        StdMapObserver::from_mut_ptr("edges", std::ptr::addr_of_mut!(FUZZ_COV_MAP).cast::<u8>(), COVERAGE_MAP_SIZE)
    };
    let mut feedback = MaxMapFeedback::new(&observer);
    let mut objective = CrashFeedback::new();

    let mut state = StdState::new(
        StdRand::with_seed(0x5253_4558_2026_0001),
        InMemoryCorpus::<BytesInput>::new(),
        OnDiskCorpus::new(&args.crashes_dir).expect("create crashes corpus dir"),
        &mut feedback,
        &mut objective,
    )
    .expect("initialize LibAFL StdState");

    let monitor = SimpleMonitor::new(|_| {});
    let mut mgr = SimpleEventManager::new(monitor);
    let scheduler = QueueScheduler::new();
    let mut fuzzer = StdFuzzer::new(scheduler, feedback, objective);

    #[allow(deprecated)]
    let mut executor = InProcessExecutor::new(
        &mut harness,
        tuple_list!(observer),
        &mut fuzzer,
        &mut state,
        &mut mgr,
    )
    .expect("initialize LibAFL InProcessExecutor");

    for (_, bytes) in seeds {
        let _ = fuzzer.evaluate_input(&mut state, &mut executor, &mut mgr, &BytesInput::new(bytes));
    }

    let mutator = HavocScheduledMutator::new(havoc_mutations());
    let mut stages = tuple_list!(StdMutationalStage::new(mutator));

    let deadline = Instant::now() + Duration::from_secs(args.seconds);
    let mut rounds = 0u64;
    while Instant::now() < deadline {
        fuzzer
            .fuzz_one(&mut stages, &mut executor, &mut state, &mut mgr)
            .expect("LibAFL fuzz_one failed");
        rounds += 1;
        if state.solutions().count() > 0 {
            eprintln!(
                "[libafl-fuzz] CRASH FOUND! {} solution(s) saved under {}",
                state.solutions().count(),
                args.crashes_dir.display()
            );
            std::process::exit(1);
        }
    }

    println!(
        "[libafl-fuzz] Completed {rounds} mutation rounds in {}s: corpus={} solutions={} (0 crashes)",
        args.seconds,
        state.corpus().count(),
        state.solutions().count()
    );
}
