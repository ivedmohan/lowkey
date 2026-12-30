//! lowkey-bench: the numbers in the README come from here, nowhere else.
//!
//!   lowkey-bench install <pack-id>                 download + verify + unpack a pack (and the VAD) into the app model dir
//!   lowkey-bench file <pack-id> <lang> <wav> [threads]   full-context pass + streaming pass over a 16 kHz mono s16 WAV
//!   lowkey-bench mic <pack-id> <lang> <seconds>    live microphone test through lowkey-core (capture -> resample -> recognizer)
use anyhow::{Context, Result, bail};
use lowkey_core::{Catalog, ModelDir, Recognizer, RecognizerEvent};
use std::time::{Duration, Instant};
use tinyasr::{Event, Models, Options, Session, Transcription};

fn main() -> Result<()> {
    env_logger::init();
    let a: Vec<String> = std::env::args().collect();
    let dir = ModelDir::default_dir()?;
    match a.get(1).map(String::as_str) {
        Some("install") => install(&dir, &a[2]),
        Some("file") => file(&dir, &a[2], &a[3], &a[4], a.get(5).map(|t| t.parse().unwrap()).unwrap_or(4)),
        Some("level") => level(a.get(2).map(|t| t.parse().unwrap()).unwrap_or(5)),
        Some("mic") => mic(&dir, &a[2], &a[3], a.get(4).map(|t| t.parse().unwrap()).unwrap_or(8)),
        _ => bail!("usage: lowkey-bench install <pack> | file <pack> <lang> <wav> [threads] | mic <pack> <lang> [seconds]"),
    }
}

fn install(dir: &ModelDir, pack: &str) -> Result<()> {
    let cat = Catalog::builtin();
    let t0 = Instant::now();
    let mut last = String::new();
    dir.install_pack(&cat, pack, |p| {
        let line = format!("{} {} {:.0}%", p.file, p.stage, if p.total > 0 { p.received as f64 * 100.0 / p.total as f64 } else { 0.0 });
        if line != last {
            eprintln!("{line}");
            last = line;
        }
    })?;
    println!("installed {pack} into {} in {:.1}s", dir.root.display(), t0.elapsed().as_secs_f32());
    Ok(())
}

fn read_wav(p: &str) -> Result<Vec<f32>> {
    let b = std::fs::read(p).with_context(|| format!("read {p}"))?;
    if &b[0..4] != b"RIFF" {
        bail!("not a RIFF wav");
    }
    let (mut i, mut data, mut bits, mut ch, mut sr) = (12usize, None, 16u16, 1u16, 0u32);
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let sz = u32::from_le_bytes(b[i + 4..i + 8].try_into()?) as usize;
        if id == b"fmt " {
            ch = u16::from_le_bytes(b[i + 10..i + 12].try_into()?);
            sr = u32::from_le_bytes(b[i + 12..i + 16].try_into()?);
            bits = u16::from_le_bytes(b[i + 22..i + 24].try_into()?);
        }
        if id == b"data" {
            data = Some((i + 8, sz));
            break;
        }
        i += 8 + sz + (sz & 1);
    }
    if (ch, sr, bits) != (1, 16000, 16) {
        bail!("need 16 kHz mono s16 wav, got ch={ch} sr={sr} bits={bits}");
    }
    let (o, n) = data.context("no data chunk")?;
    Ok(b[o..o + n].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect())
}

fn text(ws: &[tinyasr::Word]) -> String {
    lowkey_core::recognizer::words_to_text(ws)
}

fn rss_mb() -> u64 {
    let o = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().ok();
    o.and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u64>().ok()).unwrap_or(0) / 1024
}

fn file(dir: &ModelDir, pack: &str, lang: &str, wav: &str, threads: usize) -> Result<()> {
    let t0 = Instant::now();
    let mut m = Models::load_file(dir.pack_path(pack), dir.vad_path()).map_err(|e| anyhow::anyhow!("load: {e}"))?;
    m.set_threads(threads);
    let load_ms = t0.elapsed().as_millis();
    let pcm = read_wav(wav)?;
    let secs = pcm.len() as f32 / 16000.0;
    println!("pack={pack} lang={lang} threads={threads} langs={:?} load={load_ms}ms audio={secs:.2}s rss_after_load={}MB", m.langs(), rss_mb());

    let t = Instant::now();
    let mut tr = Transcription::new(&m, lang, 4).map_err(|e| anyhow::anyhow!("{e}"))?;
    tr.push(&pcm);
    tr.finish();
    let mut out = Vec::new();
    for ws in tr.by_ref() {
        out.extend(ws);
    }
    let dt = t.elapsed().as_secs_f32();
    println!("FILE   beam4: {dt:.3}s  ({:.0}x realtime)\n  -> {}", secs / dt, text(&out));

    let t = Instant::now();
    let c0 = Instant::now();
    let mut s = Session::new(&m, lang, Options { clock: Some(Box::new(move || c0.elapsed().as_secs_f64())), ..Default::default() }).map_err(|e| anyhow::anyhow!("{e}"))?;
    let (mut committed, mut first_partial, mut n_partial, mut fed) = (Vec::new(), None, 0, 0f32);
    for chunk in pcm.chunks(1600) {
        fed += chunk.len() as f32 / 16000.0;
        for e in s.push(chunk) {
            match e {
                Event::Commit(ws) => committed.extend(ws),
                Event::Partial { .. } => {
                    n_partial += 1;
                    first_partial.get_or_insert(fed);
                }
                Event::Replace(ws) => committed = ws,
                Event::Eou { .. } => {}
            }
        }
    }
    for e in s.finish() {
        match e {
            Event::Commit(ws) => committed.extend(ws),
            Event::Replace(ws) => committed = ws,
            _ => {}
        }
    }
    let dt = t.elapsed().as_secs_f32();
    println!("STREAM compute {dt:.3}s for {secs:.2}s audio ({:.0}x realtime), partial updates={n_partial}, first partial after {:.2}s of audio\n  -> {}", secs / dt, first_partial.unwrap_or(-1.0), text(&committed));
    println!("rss_end={}MB", rss_mb());
    Ok(())
}

/// Print per-second sample count and RMS of what the capture pipeline delivers (after resampling to 16 kHz).
fn level(seconds: u64) -> Result<()> {
    let (tx, rx) = std::sync::mpsc::channel::<Vec<f32>>();
    let cap = lowkey_core::audio::Capture::start(move |c| {
        let _ = tx.send(c);
    })?;
    println!("device '{}' at {} Hz", cap.device_name, cap.device_rate);
    let t0 = Instant::now();
    let (mut n, mut sq, mut peak, mut sec) = (0usize, 0f64, 0f32, 1u64);
    while t0.elapsed() < Duration::from_secs(seconds) {
        if let Ok(c) = rx.recv_timeout(Duration::from_millis(50)) {
            n += c.len();
            for &x in &c {
                sq += (x as f64) * (x as f64);
                peak = peak.max(x.abs());
            }
        }
        if t0.elapsed() >= Duration::from_secs(sec) {
            println!("s{sec}: samples={n} rms={:.4} peak={peak:.3}", if n > 0 { (sq / n as f64).sqrt() } else { 0.0 });
            n = 0; sq = 0.0; peak = 0.0; sec += 1;
        }
    }
    cap.stop();
    Ok(())
}

fn mic(dir: &ModelDir, pack: &str, lang: &str, seconds: u64) -> Result<()> {
    let (tx, rx) = std::sync::mpsc::channel::<RecognizerEvent>();
    let rec = Recognizer::load(dir, pack, 4, move |e| {
        let _ = tx.send(e);
    })?;
    println!("pack langs: {:?}", rec.langs());
    let rec2 = rec.clone();
    let cap = lowkey_core::audio::Capture::start(move |chunk| rec2.feed(chunk))?;
    println!("capturing from '{}' at {} Hz for {seconds}s; speak now", cap.device_name, cap.device_rate);
    rec.start(lang, 4)?;
    let t0 = Instant::now();
    let mut last = String::new();
    while t0.elapsed() < Duration::from_secs(seconds) {
        if let Ok(e) = rx.recv_timeout(Duration::from_millis(100)) {
            if let RecognizerEvent::Partial(t) = e {
                let s = t.text();
                if s != last {
                    println!("[{:5.2}s] {s}", t0.elapsed().as_secs_f32());
                    last = s;
                }
            } else {
                println!("{e:?}");
            }
        }
    }
    cap.stop();
    rec.stop()?;
    loop {
        match rx.recv_timeout(Duration::from_secs(5))? {
            RecognizerEvent::Final(t) => {
                println!("FINAL: {}", t.text());
                break;
            }
            other => println!("{other:?}"),
        }
    }
    Ok(())
}
