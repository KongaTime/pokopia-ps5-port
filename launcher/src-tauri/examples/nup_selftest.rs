// SPDX-License-Identifier: GPL-3.0-or-later
//! Self-test of the launcher's .nup reader (nup.rs) without a game: writes two small packages in the .nup format 1 layout, one with
//! its files stored and one with them zstd-compressed, then checks that nup::stored_in_place tells them apart and that both unpack
//! to the same bytes.   cargo run --example nup_selftest
#![allow(dead_code)]
#[path = "../src/nup.rs"]
mod nup;

use std::path::Path;

fn put32(b: &mut Vec<u8>, o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
fn put64(b: &mut Vec<u8>, o: usize, v: u64) {
    b[o..o + 8].copy_from_slice(&v.to_le_bytes());
}

/// A base package: exefs/main and romfs/data.bin.
fn write_nup(path: &Path, compress: bool, main: &[u8], data: &[u8]) {
    let blobs: Vec<Vec<u8>> = [main, data].iter().map(|b| if compress { zstd::bulk::compress(b, 3).unwrap() } else { b.to_vec() }).collect();
    let names = ["exefs", "romfs", "main", "data.bin"];
    let mut pool = Vec::new();
    let mut name_at = Vec::new();
    for n in names {
        name_at.push((pool.len() as u32, n.len() as u32));
        pool.extend_from_slice(n.as_bytes());
    }
    // ids: dirs 0 root, 1 exefs, 2 romfs; files 3 main, 4 data.bin. Child slots: root [1, 2], exefs [3], romfs [4].
    let slots = [1u32, 2, 3, 4];
    let (npkg, ndir, nfile) = (1usize, 3usize, 2usize);
    let slots_at = 0x30 + npkg * 0x40 + ndir * 0x18 + nfile * 0x50;
    let pool_at = slots_at + slots.len() * 4;
    let mut toc = vec![0u8; pool_at + pool.len()];
    toc[0..4].copy_from_slice(b"TOC\x01");
    put32(&mut toc, 4, npkg as u32);
    put64(&mut toc, 8, ndir as u64);
    put64(&mut toc, 0x10, nfile as u64);
    put64(&mut toc, 0x18, pool_at as u64);
    put64(&mut toc, 0x20, pool.len() as u64);
    let p = 0x30;
    put64(&mut toc, p, 0x0400A3A01EE4C000);
    put32(&mut toc, p + 8, 0);
    put32(&mut toc, p + 0xC, 1);
    put32(&mut toc, p + 0x10, 2);
    put32(&mut toc, p + 0x14, 0);
    toc[p + 0x18] = 0; // base
    let d = 0x30 + npkg * 0x40;
    for (i, (first, count, name)) in [(0u32, 2u32, None), (2, 1, Some(0usize)), (3, 1, Some(1))].iter().enumerate() {
        let o = d + i * 0x18;
        let (no, nl) = name.map(|n| name_at[n]).unwrap_or((0, 0));
        put32(&mut toc, o, no);
        put32(&mut toc, o + 4, nl);
        put32(&mut toc, o + 8, *first);
        put32(&mut toc, o + 0xC, *count);
    }
    let data_at = 0x80u64;
    let mut off = data_at;
    let f = d + ndir * 0x18;
    for (i, (raw, blob)) in [main, data].iter().zip(&blobs).enumerate() {
        let o = f + i * 0x50;
        put32(&mut toc, o, name_at[2 + i].0);
        put32(&mut toc, o + 4, name_at[2 + i].1);
        put64(&mut toc, o + 8, raw.len() as u64);
        put64(&mut toc, o + 0x10, off);
        put64(&mut toc, o + 0x18, blob.len() as u64);
        toc[o + 0x40] = compress as u8;
        off += blob.len() as u64;
    }
    for (i, s) in slots.iter().enumerate() {
        put32(&mut toc, slots_at + i * 4, *s);
    }
    toc[pool_at..].copy_from_slice(&pool);
    let toc_at = off;
    let total = toc_at + toc.len() as u64;
    let mut sb = vec![0u8; 0x80];
    sb[0..4].copy_from_slice(b"NUP\x01");
    put64(&mut sb, 8, toc_at);
    put64(&mut sb, 0x10, toc.len() as u64);
    put64(&mut sb, 0x40, total);
    sb[0x50..0x60].copy_from_slice(&[compress as u8; 16]);
    let mut out = sb;
    for b in &blobs {
        out.extend_from_slice(b);
    }
    out.extend_from_slice(&toc);
    std::fs::write(path, out).unwrap();
}

fn main() {
    let dir = std::env::temp_dir().join("nup_selftest");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let main: Vec<u8> = (0..70_000u32).map(|i| (i * 7 % 251) as u8).collect();
    let data: Vec<u8> = (0..300_000u32).map(|i| (i / 3 % 256) as u8).collect();
    let mut ok = true;
    for compress in [false, true] {
        let p = dir.join(if compress { "zstd.nup" } else { "stored.nup" });
        write_nup(&p, compress, &main, &data);
        let in_place = nup::stored_in_place(&p).unwrap();
        let out = dir.join(if compress { "zstd_out" } else { "stored_out" });
        let done = nup::extract(&p, &out, &mut |_, _, _| {}, &|| false).unwrap();
        let same = std::fs::read(out.join("base/exefs/main")).unwrap() == main && std::fs::read(out.join("base/romfs/data.bin")).unwrap() == data;
        println!("{}: stored_in_place={} unpacked={} bytes match={}", p.file_name().unwrap().to_string_lossy(), in_place, done, same);
        ok &= in_place == !compress && done && same;
    }
    println!("{}", if ok { "PASS" } else { "FAIL" });
    std::process::exit(if ok { 0 } else { 1 });
}
