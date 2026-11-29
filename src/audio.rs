//! Запис із мікрофона за замовчуванням → моно 16 кГц f32 (формат Whisper).
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::{Arc, Mutex};

pub struct Recorder {
    _stream: cpal::Stream,
    buf: Arc<Mutex<Vec<f32>>>,
    rate: u32,
}

impl Recorder {
    pub fn start(max_sec: u64) -> Result<Self, String> {
        let dev = cpal::default_host().default_input_device().ok_or("немає мікрофона за замовчуванням")?;
        let sup = dev.default_input_config().map_err(|e| format!("конфіг мікрофона: {e}"))?;
        let cfg = sup.config();
        let (ch, rate) = (cfg.channels as usize, cfg.sample_rate);
        let cap = rate as usize * max_sec as usize;
        let buf = Arc::new(Mutex::new(Vec::with_capacity(rate as usize * 10)));
        let err = |e| crate::win::log(&format!("Помилка потоку мікрофона: {e}"));

        // мікс каналів у моно; обрізаємо на max_sec
        fn push<T: Copy>(b: &Mutex<Vec<f32>>, data: &[T], ch: usize, cap: usize, conv: fn(T) -> f32) {
            let mut b = b.lock().unwrap();
            for frame in data.chunks(ch) {
                if b.len() >= cap {
                    return;
                }
                b.push(frame.iter().map(|&s| conv(s)).sum::<f32>() / ch as f32);
            }
        }
        let b2 = buf.clone();
        let stream = match sup.sample_format() {
            cpal::SampleFormat::F32 => dev.build_input_stream::<f32, _, _>(
                cfg, move |d, _| push(&b2, d, ch, cap, |s| s), err, None),
            cpal::SampleFormat::I16 => dev.build_input_stream::<i16, _, _>(
                cfg, move |d, _| push(&b2, d, ch, cap, |s| s as f32 / 32768.0), err, None),
            cpal::SampleFormat::I32 => dev.build_input_stream::<i32, _, _>(
                cfg, move |d, _| push(&b2, d, ch, cap, |s| s as f32 / 2_147_483_648.0), err, None),
            f => return Err(format!("непідтримуваний формат мікрофона {f:?}")),
        }.map_err(|e| format!("відкриття мікрофона: {e}"))?;
        stream.play().map_err(|e| format!("старт мікрофона: {e}"))?;
        Ok(Recorder { _stream: stream, buf, rate })
    }

    /// Зупиняє запис і повертає 16 кГц моно.
    pub fn finish(self) -> Vec<f32> {
        let rate = self.rate;
        let buf = std::mem::take(&mut *self.buf.lock().unwrap());
        drop(self); // закриває потік мікрофона
        resample_16k(&buf, rate)
    }
}

/// Ресемплінг усередненням вікна (працює як простий фільтр низьких частот для зниження частоти).
pub fn resample_16k(x: &[f32], rate: u32) -> Vec<f32> {
    if rate == 16_000 || x.is_empty() {
        return x.to_vec();
    }
    let ratio = rate as f64 / 16_000.0;
    let n = (x.len() as f64 / ratio) as usize;
    (0..n)
        .map(|i| {
            let a = (i as f64 * ratio) as usize;
            let b = (((i + 1) as f64 * ratio) as usize).clamp(a + 1, x.len());
            x[a..b].iter().sum::<f32>() / (b - a) as f32
        })
        .collect()
}

pub fn rms(x: &[f32]) -> f32 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
}
