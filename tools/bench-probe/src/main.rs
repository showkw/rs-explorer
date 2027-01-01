use std::path::PathBuf;
use std::time::{Duration, Instant};

use rs_explorer_core::entry::{EntryAttributes, FileEntry, FileKind};
use rs_explorer_core::fs_win::stream_directory_entries;
use rs_explorer_core::search::{SearchEngine, SearchEvent};
use rs_explorer_core::sort::{SortColumn, SortDirection, sort_entries};
use rs_explorer_view::TabState;

fn main() {
    let mut args = std::env::args().skip(1);
    let mut target_dir: Option<PathBuf> = None;
    let mut search_spec: Option<(PathBuf, String)> = None;
    let mut synthetic_count: usize = 100_000;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dir" => {
                if let Some(p) = args.next() {
                    target_dir = Some(PathBuf::from(p));
                }
            }
            "--search" => {
                if let (Some(p), Some(q)) = (args.next(), args.next()) {
                    search_spec = Some((PathBuf::from(p), q));
                }
            }
            "--synthetic" => {
                if let Some(raw) = args.next()
                    && let Ok(n) = raw.parse::<usize>()
                {
                    synthetic_count = n;
                }
            }
            _ => {}
        }
    }

    println!("=== rs-explorer bench-probe ===");

    if let Some((root, query)) = search_spec {
        let engine = SearchEngine::spawn();
        let start = Instant::now();
        let gen_id = engine.start_search(1, root.clone(), &query, 5_000);
        let mut first_hit_ms: Option<f64> = None;
        let mut total_hits = 0usize;
        let mut final_engine = String::new();
        let mut indexed = 0usize;
        while let Ok(evt) = engine.receiver().recv_timeout(Duration::from_secs(60)) {
            match evt {
                SearchEvent::Batch {
                    generation,
                    entries,
                    ..
                } if generation == gen_id => {
                    if first_hit_ms.is_none() && !entries.is_empty() {
                        first_hit_ms = Some(start.elapsed().as_secs_f64() * 1000.0);
                    }
                    total_hits += entries.len();
                }
                SearchEvent::Finished {
                    generation,
                    engine: eng,
                    indexed_entries,
                    ..
                } if generation == gen_id => {
                    final_engine = format!("{eng:?}");
                    indexed = indexed_entries;
                    break;
                }
                _ => {}
            }
        }
        println!(
            "[search-cold] root={} query={} engine={} first_hit={:.2}ms total={:.2}ms hits={} indexed={}",
            root.display(),
            query,
            final_engine,
            first_hit_ms.unwrap_or(-1.0),
            start.elapsed().as_secs_f64() * 1000.0,
            total_hits,
            indexed
        );

        let warm_start = Instant::now();
        let gen2 = engine.start_search(1, root.clone(), &query, 5_000);
        let mut warm_hits = 0usize;
        let mut warm_engine = String::new();
        while let Ok(evt) = engine.receiver().recv_timeout(Duration::from_secs(30)) {
            match evt {
                SearchEvent::Batch {
                    generation,
                    entries,
                    ..
                } if generation == gen2 => warm_hits += entries.len(),
                SearchEvent::Finished {
                    generation,
                    engine: eng,
                    ..
                } if generation == gen2 => {
                    warm_engine = format!("{eng:?}");
                    break;
                }
                _ => {}
            }
        }
        println!(
            "[search-warm] root={} query={} engine={} elapsed={:.2}ms hits={}",
            root.display(),
            query,
            warm_engine,
            warm_start.elapsed().as_secs_f64() * 1000.0,
            warm_hits
        );
        return;
    }

    // 1. Real Win32 directory streaming enumeration benchmark (if requested).
    if let Some(dir) = target_dir {
        let start = Instant::now();
        let mut batches = 0usize;
        match stream_directory_entries(&dir, |batch| {
            if !batch.is_empty() {
                batches += 1;
            }
            true
        }) {
            Ok(total) => {
                let elapsed = start.elapsed();
                let ms = elapsed.as_secs_f64() * 1000.0;
                println!(
                    "[real-dir] path={} entries={} batches={} elapsed={:.2}ms",
                    dir.display(),
                    total,
                    batches,
                    ms
                );
            }
            Err(err) => {
                eprintln!("[real-dir] error: {err}");
                std::process::exit(1);
            }
        }
    }

    // 2. Synthetic large-directory benchmark: natural sort + instant Pinyin/substring filter.
    let gen_start = Instant::now();
    let mut entries = Vec::with_capacity(synthetic_count);
    for i in 0..synthetic_count {
        let is_dir = i % 10 == 0;
        let name = if is_dir {
            format!("项目目录_{}", (i * 7919) % synthetic_count)
        } else {
            format!("Report_file_{}.txt", (i * 7919) % synthetic_count)
        };
        entries.push(FileEntry::new(
            name,
            PathBuf::from(format!(r"C:\bench\item_{i}")),
            if is_dir {
                FileKind::Directory
            } else {
                FileKind::File
            },
            if is_dir { None } else { Some((i as u64) * 512) },
            Some(1_700_000_000 + i as i64),
            EntryAttributes::default(),
        ));
    }
    let gen_ms = gen_start.elapsed().as_secs_f64() * 1000.0;

    let sort_start = Instant::now();
    sort_entries(&mut entries, SortColumn::Name, SortDirection::Asc);
    let sort_ms = sort_start.elapsed().as_secs_f64() * 1000.0;

    let mut tab = TabState::new(
        1,
        PathBuf::from(r"C:\bench"),
        true,
        SortColumn::Name,
        SortDirection::Asc,
    );
    tab.begin_refresh(1);
    tab.accept_batch(1, false, entries);
    tab.finish_load(1, false, sort_ms as u64, false);

    let filter_start = Instant::now();
    tab.set_filter_query("xm".to_string());
    let filter_ms = filter_start.elapsed().as_secs_f64() * 1000.0;

    println!(
        "[synthetic] n={} build={:.2}ms natural_sort={:.2}ms pinyin_filter(xm)={:.2}ms hits={}",
        synthetic_count,
        gen_ms,
        sort_ms,
        filter_ms,
        tab.visible_len()
    );
}
