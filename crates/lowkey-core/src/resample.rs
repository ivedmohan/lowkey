//! Small windowed-sinc resampler to 16 kHz. Zero dependencies; good enough for speech (stop band well above 8 kHz
//! content is what matters, and this keeps it). Streaming: feed arbitrary chunks, get resampled output.
pub struct Resampler {
    ratio: f64, // input samples per output sample
    taps: usize,
    kernel_half: usize,
    buf: Vec<f32>,
    pos: f64, // position of the next output sample, in input-sample units, relative to buf[0]
    cutoff: f64,
}

impl Resampler {
    pub fn new(from_hz: u32, to_hz: u32) -> Resampler {
        let ratio = from_hz as f64 / to_hz as f64;
        let kernel_half = 16usize;
        Resampler { ratio, taps: kernel_half * 2, kernel_half, buf: Vec::new(), pos: 0.0, cutoff: (0.45 / ratio.max(1.0)).min(0.45) }
    }

    pub fn is_identity(&self) -> bool {
        (self.ratio - 1.0).abs() < 1e-9
    }

    /// Mono input in, mono output out.
    pub fn process(&mut self, input: &[f32]) -> Vec<f32> {
        if self.is_identity() {
            return input.to_vec();
        }
        self.buf.extend_from_slice(input);
        let mut out = Vec::with_capacity((input.len() as f64 / self.ratio) as usize + 2);
        // we can produce an output at `pos` once buf holds pos + kernel_half + 1 samples
        while (self.pos + self.kernel_half as f64 + 1.0) < self.buf.len() as f64 {
            let center = self.pos;
            let i0 = center.floor() as isize - self.kernel_half as isize + 1;
            let mut acc = 0.0f64;
            let mut wsum = 0.0f64;
            for k in 0..self.taps {
                let i = i0 + k as isize;
                if i < 0 {
                    continue;
                }
                let x = i as f64 - center;
                let w = windowed_sinc(x, self.cutoff, self.kernel_half as f64);
                acc += w * self.buf[i as usize] as f64;
                wsum += w;
            }
            out.push(if wsum.abs() > 1e-12 { (acc / wsum) as f32 } else { 0.0 });
            self.pos += self.ratio;
        }
        // drop consumed input, keep kernel_half of history
        let keep_from = (self.pos.floor() as usize).saturating_sub(self.kernel_half + 1);
        if keep_from > 0 {
            self.buf.drain(..keep_from);
            self.pos -= keep_from as f64;
        }
        out
    }
}

fn windowed_sinc(x: f64, cutoff: f64, half: f64) -> f64 {
    if x.abs() >= half {
        return 0.0;
    }
    let sinc = if x == 0.0 { 1.0 } else { (2.0 * std::f64::consts::PI * cutoff * x).sin() / (std::f64::consts::PI * x) };
    // Blackman window
    let n = x / half; // -1..1
    let w = 0.42 + 0.5 * (std::f64::consts::PI * n).cos() + 0.08 * (2.0 * std::f64::consts::PI * n).cos();
    sinc * w
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_a_1khz_tone_and_length() {
        let from = 48_000;
        let n = from as usize; // 1 s
        let input: Vec<f32> = (0..n).map(|i| (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / from as f32).sin()).collect();
        let mut r = Resampler::new(from, 16_000);
        let out = r.process(&input);
        assert!((out.len() as i64 - 16_000).abs() < 40, "got {}", out.len());
        // amplitude preserved in the middle
        let mid = &out[4000..12000];
        let peak = mid.iter().fold(0.0f32, |a, &b| a.max(b.abs()));
        assert!(peak > 0.9 && peak < 1.1, "peak {peak}");
    }
}
