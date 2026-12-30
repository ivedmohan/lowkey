//! A worker thread that owns the loaded TinyASR models and runs one streaming session at a time.
//! Feed it 16 kHz mono audio; it reports the transcript as it firms up, and the final text on stop.
use crate::models::ModelDir;
use anyhow::{Result, anyhow};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tinyasr::{Event, Models, Options, Session, Word};

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Transcript {
    /// Final words; never change.
    pub committed: String,
    /// Open sentence from the full-context re-decode (fairly sure).
    pub open: String,
    /// Newest streaming words (least sure).
    pub tail: String,
}

impl Transcript {
    pub fn text(&self) -> String {
        join_parts([&self.committed, &self.open, &self.tail])
    }
    pub fn is_empty(&self) -> bool {
        self.committed.is_empty() && self.open.is_empty() && self.tail.is_empty()
    }
}

fn join_parts<'a>(parts: impl IntoIterator<Item = &'a String>) -> String {
    let mut s = String::new();
    for p in parts {
        if p.is_empty() {
            continue;
        }
        if !s.is_empty() && !s.ends_with(' ') {
            s.push(' ');
        }
        s.push_str(p);
    }
    s
}

pub fn words_to_text(ws: &[Word]) -> String {
    let mut s = String::new();
    for w in ws {
        if !s.is_empty() && !w.join {
            s.push(' ');
        }
        s.push_str(&w.text);
    }
    s
}

#[derive(Debug, Clone)]
pub enum RecognizerEvent {
    Started { lang: String },
    Partial(Transcript),
    Final(Transcript),
    Error(String),
}

enum Cmd {
    Start { lang: String, beam: usize },
    Audio(Vec<f32>),
    Stop,
    Shutdown,
}

/// Handle to the worker. Cheap to clone.
#[derive(Clone)]
pub struct Recognizer {
    tx: mpsc::Sender<Cmd>,
    langs: Arc<Vec<String>>,
    pack_id: Arc<str>,
    busy: Arc<Mutex<bool>>,
}

impl Recognizer {
    /// Load `pack_id` from `dir` and spawn the worker. `threads` > 1 parallelises the heavier steps.
    pub fn load(dir: &ModelDir, pack_id: &str, threads: usize, on_event: impl Fn(RecognizerEvent) + Send + 'static) -> Result<Recognizer> {
        let asr = dir.pack_path(pack_id);
        let vad = dir.vad_path();
        if !asr.is_file() {
            return Err(anyhow!("model not installed: {}", asr.display()));
        }
        if !vad.is_file() {
            return Err(anyhow!("VAD not installed: {}", vad.display()));
        }
        let t0 = Instant::now();
        let mut models = Models::load_file(&asr, &vad).map_err(|e| anyhow!("load {}: {e}", asr.display()))?;
        models.set_threads(threads.max(1));
        let langs: Vec<String> = models.langs().iter().map(|s| s.to_string()).collect();
        log::info!("loaded {pack_id} ({:?}) in {} ms, threads={threads}", langs, t0.elapsed().as_millis());
        let (tx, rx) = mpsc::channel::<Cmd>();
        let busy = Arc::new(Mutex::new(false));
        let busy2 = busy.clone();
        std::thread::Builder::new().name("lowkey-asr".into()).spawn(move || worker(models, rx, on_event, busy2))?;
        Ok(Recognizer { tx, langs: Arc::new(langs), pack_id: pack_id.into(), busy })
    }

    /// Language codes this pack accepts (e.g. ["hi", "hi-Deva", "mr", "mr-Deva", "ur"]).
    pub fn langs(&self) -> &[String] {
        &self.langs
    }
    pub fn pack_id(&self) -> &str {
        &self.pack_id
    }
    pub fn is_busy(&self) -> bool {
        *self.busy.lock().unwrap()
    }

    pub fn start(&self, lang: &str, beam: usize) -> Result<()> {
        self.tx.send(Cmd::Start { lang: lang.into(), beam }).map_err(|_| anyhow!("recognizer worker is gone"))
    }
    pub fn feed(&self, pcm: Vec<f32>) {
        let _ = self.tx.send(Cmd::Audio(pcm));
    }
    pub fn stop(&self) -> Result<()> {
        self.tx.send(Cmd::Stop).map_err(|_| anyhow!("recognizer worker is gone"))
    }
    pub fn shutdown(&self) {
        let _ = self.tx.send(Cmd::Shutdown);
    }
}

struct Live<'m> {
    session: Session<'m>,
    committed: Vec<Word>,
    open: Vec<Word>,
    tail: Vec<Word>,
}

impl Live<'_> {
    fn apply(&mut self, events: Vec<Event>) -> bool {
        let mut changed = false;
        for e in events {
            match e {
                Event::Commit(ws) => {
                    self.committed.extend(ws);
                    self.open.clear();
                    self.tail.clear();
                    changed = true;
                }
                Event::Replace(ws) => {
                    self.committed = ws;
                    self.open.clear();
                    self.tail.clear();
                    changed = true;
                }
                Event::Partial { open, tail } => {
                    if open != self.open || tail != self.tail {
                        self.open = open;
                        self.tail = tail;
                        changed = true;
                    }
                }
                Event::Eou { .. } => {}
            }
        }
        changed
    }
    fn transcript(&self) -> Transcript {
        Transcript { committed: words_to_text(&self.committed), open: words_to_text(&self.open), tail: words_to_text(&self.tail) }
    }
}

fn worker(models: Models, rx: mpsc::Receiver<Cmd>, on_event: impl Fn(RecognizerEvent), busy: Arc<Mutex<bool>>) {
    let models = &models;
    let mut live: Option<Live<'_>> = None;
    while let Ok(cmd) = rx.recv() {
        match cmd {
            Cmd::Start { lang, beam } => {
                if live.is_some() {
                    on_event(RecognizerEvent::Error("start while a session is active; ignoring".into()));
                    continue;
                }
                let t0 = Instant::now();
                let opt = Options { clock: Some(Box::new(move || t0.elapsed().as_secs_f64())), beam, ..Default::default() };
                match Session::new(models, &lang, opt) {
                    Ok(session) => {
                        live = Some(Live { session, committed: Vec::new(), open: Vec::new(), tail: Vec::new() });
                        *busy.lock().unwrap() = true;
                        on_event(RecognizerEvent::Started { lang });
                    }
                    Err(e) => on_event(RecognizerEvent::Error(format!("session: {e}"))),
                }
            }
            Cmd::Audio(pcm) => {
                if let Some(l) = live.as_mut() {
                    let evs = l.session.push(&pcm);
                    if l.apply(evs) {
                        on_event(RecognizerEvent::Partial(l.transcript()));
                    }
                }
            }
            Cmd::Stop => {
                if let Some(mut l) = live.take() {
                    let evs = l.session.finish();
                    l.apply(evs);
                    *busy.lock().unwrap() = false;
                    on_event(RecognizerEvent::Final(l.transcript()));
                }
            }
            Cmd::Shutdown => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn join_respects_join_flag_and_parts() {
        let ws = vec![
            Word { text: "Hello,".into(), start: 0.0, end: 0.3, join: false },
            Word { text: "world".into(), start: 0.4, end: 0.8, join: false },
            Word { text: ".".into(), start: 0.8, end: 0.8, join: true },
        ];
        assert_eq!(words_to_text(&ws), "Hello, world.");
        let t = Transcript { committed: "Hello, world.".into(), open: "How are".into(), tail: "you".into() };
        assert_eq!(t.text(), "Hello, world. How are you");
    }
}
