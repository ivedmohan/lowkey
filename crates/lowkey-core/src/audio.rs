//! Microphone capture: opens the default input device, downmixes to mono, resamples to 16 kHz, and hands chunks
//! to a callback. The cpal stream lives on its own thread (it is not Send on every platform) until `stop()`.
use crate::resample::Resampler;
use anyhow::{Result, anyhow};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::mpsc;
use std::thread::JoinHandle;

pub struct Capture {
    stop: mpsc::Sender<()>,
    join: Option<JoinHandle<()>>,
    pub device_name: String,
    pub device_rate: u32,
}

impl Capture {
    /// Start capturing. `on_chunk` receives 16 kHz mono f32 in [-1, 1]; it is called from the audio thread, so keep
    /// it cheap (push to a channel).
    pub fn start(on_chunk: impl FnMut(Vec<f32>) + Send + 'static) -> Result<Capture> {
        Self::start_with(on_chunk, |e| log::error!("audio stream error: {e}"))
    }

    /// Like `start`, with a callback for stream errors (device unplugged, format change). After an error the stream
    /// delivers nothing more; the caller should stop this capture and start a new one.
    pub fn start_with(on_chunk: impl FnMut(Vec<f32>) + Send + 'static, on_error: impl FnMut(String) + Send + 'static) -> Result<Capture> {
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (init_tx, init_rx) = mpsc::channel::<Result<(String, u32)>>();
        let join = std::thread::Builder::new().name("lowkey-audio".into()).spawn(move || {
            let mut on_chunk = on_chunk;
            let mut on_error = on_error;
            let built = (|| -> Result<(cpal::Stream, String, u32)> {
                let host = cpal::default_host();
                let device = host.default_input_device().ok_or_else(|| anyhow!("no default input device"))?;
                let name = device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "unknown".into());
                let cfg = device.default_input_config().map_err(|e| anyhow!("default input config: {e}"))?;
                let rate = cfg.sample_rate();
                let channels = cfg.channels() as usize;
                let format = cfg.sample_format();
                let stream_cfg: cpal::StreamConfig = cfg.into();
                let mut rs = Resampler::new(rate, crate::SAMPLE_RATE);
                let err_fn = move |e: cpal::Error| on_error(e.to_string());
                let mut mono: Vec<f32> = Vec::new();
                let mut handle = move |frames: Vec<f32>| {
                    // frames are already mono f32 here
                    let out = rs.process(&frames);
                    if !out.is_empty() {
                        on_chunk(out);
                    }
                };
                macro_rules! build {
                    ($t:ty, $conv:expr) => {
                        device.build_input_stream(
                            stream_cfg.clone(),
                            move |data: &[$t], _| {
                                mono.clear();
                                mono.reserve(data.len() / channels);
                                for frame in data.chunks_exact(channels) {
                                    let s: f32 = frame.iter().map(|&x| $conv(x)).sum::<f32>() / channels as f32;
                                    mono.push(s);
                                }
                                handle(std::mem::take(&mut mono));
                            },
                            err_fn,
                            None,
                        )
                    };
                }
                let stream = match format {
                    cpal::SampleFormat::F32 => build!(f32, |x: f32| x),
                    cpal::SampleFormat::I16 => build!(i16, |x: i16| x as f32 / 32768.0),
                    cpal::SampleFormat::U16 => build!(u16, |x: u16| (x as f32 - 32768.0) / 32768.0),
                    cpal::SampleFormat::I32 => build!(i32, |x: i32| x as f32 / 2147483648.0),
                    other => return Err(anyhow!("unsupported sample format {other:?}")),
                }
                .map_err(|e| anyhow!("build input stream: {e}"))?;
                stream.play().map_err(|e| anyhow!("start stream: {e}"))?;
                Ok((stream, name, rate))
            })();
            match built {
                Ok((stream, name, rate)) => {
                    let _ = init_tx.send(Ok((name, rate)));
                    let _ = stop_rx.recv(); // block until stop() or drop
                    drop(stream);
                }
                Err(e) => {
                    let _ = init_tx.send(Err(e));
                }
            }
        })?;
        let (device_name, device_rate) = init_rx.recv().map_err(|_| anyhow!("audio thread died"))??;
        Ok(Capture { stop: stop_tx, join: Some(join), device_name, device_rate })
    }

    pub fn stop(mut self) {
        let _ = self.stop.send(());
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}
