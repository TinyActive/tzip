//! Parameter sweep for the TZIP block codec (development tool, not shipped).
//!
//! `cargo run --release -p archive-core --example zstd_sweep -- <file> [offset_mib] [len_mib] [threads] [levels] [blocks_mib] [ldm]`
//!
//! Each cell compresses the region as independent blocks (like TZIP does) on `threads` threads and prints the
//! compressed size, the wall time and the summed CPU time of the compressors, plus the decompression time.
//! `levels` and `blocks_mib` are comma separated (defaults: 1,3,5,7,9,11,13,15,17,19 and 4,8,16,32); `ldm` is
//! `0`, `1` or `both`. Only aggregate numbers are printed, never file content.

use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;
use zstd::bulk::{Compressor, Decompressor};
use zstd::zstd_safe::CParameter;

fn list<T: std::str::FromStr + Clone>(s: Option<&String>, default: &[T]) -> Vec<T> {
    match s {
        Some(s) => s.split(',').filter_map(|v| v.trim().parse().ok()).collect(),
        None => default.to_vec(),
    }
}

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = args.first().expect("usage: zstd_sweep <file> [offset_mib] [len_mib] [threads] [levels] [blocks_mib] [ldm]");
    let offset: u64 = args.get(1).and_then(|v| v.parse().ok()).unwrap_or(0);
    let len: usize = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(128);
    let threads: usize = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(4);
    let levels: Vec<i32> = list(args.get(4), &[1, 3, 5, 7, 9, 11, 13, 15, 17, 19]);
    let blocks: Vec<usize> = list(args.get(5), &[4, 8, 16, 32]);
    let ldms: Vec<bool> = match args.get(6).map(String::as_str) {
        Some("1") => vec![true],
        Some("both") => vec![false, true],
        _ => vec![false],
    };

    let mut f = std::fs::File::open(path)?;
    f.seek(SeekFrom::Start(offset << 20))?;
    let mut data = Vec::with_capacity(len << 20);
    f.take((len as u64) << 20).read_to_end(&mut data)?;
    let total = data.len();
    println!("region: {} MiB at {} MiB, {} threads", total >> 20, offset, threads);
    println!("level block_MiB ldm  size_bytes  ratio   wall_s  cpu_s  MB/s(wall)  decomp_s");

    for &ldm in &ldms {
        for &bm in &blocks {
            let bs = bm << 20;
            let chunks: Vec<&[u8]> = data.chunks(bs).collect();
            for &level in &levels {
                let next = AtomicUsize::new(0);
                let start = Instant::now();
                let results: Vec<(usize, Vec<u8>, f64)> = std::thread::scope(|s| {
                    let hs: Vec<_> = (0..threads.min(chunks.len()))
                        .map(|_| {
                            s.spawn(|| {
                                let mut out = Vec::new();
                                let mut c = Compressor::new(level).expect("zstd init");
                                c.include_checksum(true).expect("checksum");
                                if ldm {
                                    c.set_parameter(CParameter::EnableLongDistanceMatching(true)).expect("ldm");
                                }
                                loop {
                                    let i = next.fetch_add(1, Ordering::SeqCst);
                                    let Some(chunk) = chunks.get(i) else { break };
                                    let t = Instant::now();
                                    let z = c.compress(chunk).expect("compress");
                                    out.push((i, z, t.elapsed().as_secs_f64()));
                                }
                                out
                            })
                        })
                        .collect();
                    hs.into_iter().flat_map(|h| h.join().expect("worker")).collect()
                });
                let wall = start.elapsed().as_secs_f64();
                let cpu: f64 = results.iter().map(|r| r.2).sum();
                let size: usize = results.iter().map(|r| r.1.len().min(chunks[r.0].len())).sum();
                let mut dec = Decompressor::new()?;
                let t = Instant::now();
                for (i, z, _) in &results {
                    let out = dec.decompress(z, chunks[*i].len())?;
                    assert_eq!(out.len(), chunks[*i].len());
                }
                let dwall = t.elapsed().as_secs_f64() / threads.min(chunks.len()) as f64;
                println!(
                    "{level:>5} {bm:>8} {:>3} {size:>11} {:>6.2}% {wall:>7.2} {cpu:>6.2} {:>10.0} {dwall:>9.2}",
                    if ldm { "on" } else { "off" },
                    size as f64 * 100.0 / total as f64,
                    (total >> 20) as f64 / wall,
                );
            }
        }
    }
    Ok(())
}
