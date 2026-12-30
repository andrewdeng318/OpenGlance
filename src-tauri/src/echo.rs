//! Waveform-domain acoustic echo suppression for dual-source capture.
//! Runs on the audio worker using a bounded, timestamped far-end reference buffer.
use std::collections::VecDeque;
use std::f32::consts::PI;
use std::time::{Duration, Instant};

const SAMPLE_RATE: u32 = 16_000;
const MAX_REF_SAMPLES: usize = (SAMPLE_RATE as usize) * 16;
const SEGMENT_SPLIT_SAMPLES: usize = (SAMPLE_RATE as usize) * 2;
pub(crate) const MAX_CONTIGUOUS_GAP: Duration = Duration::from_millis(80);
const MIN_REF_RMS: f32 = 0.002;

const PRE_MS: u64 = 600;
const POST_MS: u64 = 250;
const PRE_ALIGN_SAMPLES: usize = 128; // 8 ms pre-cursor margin for the causal filter.

const BLOCK_SIZE: usize = 256; // 16 ms @ 16 kHz.
const FFT_SIZE: usize = 512; // 50% overlap-save.
const PARTITIONS: usize = 6; // 1536 taps = 96 ms room impulse response.

const MIN_CHUNK_MS: u64 = 160;
const DELAY_DECIM: usize = 4; // 4 kHz for fast, robust GCC-PHAT delay search.
const MAX_DELAY_FRAMES_4K: usize = 32_768; // ~8.2 s active window cap.
const MIN_DELAY_PSR: f32 = 4.5;
const MIN_APPLY_ERLE_DB: f32 = 2.0;
const MIN_SUPPRESS_ERLE_DB: f32 = 6.0;
const MIN_WEIGHT_UPDATE_ERLE_DB: f32 = 10.0;
const MAX_WARM_OFFSET_DRIFT: usize = 160; // 10 ms.

type Cpx = (f32, f32);

#[derive(Debug, PartialEq)]
pub(crate) enum EchoResult {
    Passthrough,
    Keep(Vec<f32>),
    Suppress,
}

struct RefSegment {
    start_at: Instant,
    samples: Vec<f32>,
}

impl RefSegment {
    fn end_at(&self) -> Instant {
        self.start_at + samples_duration(self.samples.len())
    }
}

#[derive(Default)]
pub(crate) struct EchoRef {
    segments: VecDeque<RefSegment>,
    total_samples: usize,
    pending_break: bool,
}

impl EchoRef {
    pub(crate) fn break_continuity(&mut self) {
        self.pending_break = true;
    }

    #[cfg(test)]
    pub(crate) fn clear(&mut self) {
        self.segments.clear();
        self.total_samples = 0;
        self.pending_break = false;
    }

    pub(crate) fn push(&mut self, end_at: Instant, raw_samples: &[f32], input_rate: u32) {
        if raw_samples.is_empty() || input_rate == 0 {
            return;
        }
        let mut pcm = downsample_to_16k(raw_samples, input_rate);
        if pcm.is_empty() {
            return;
        }
        if pcm.len() > MAX_REF_SAMPLES {
            pcm.drain(0..(pcm.len() - MAX_REF_SAMPLES));
            self.pending_break = true;
        }
        let chunk_dur = samples_duration(pcm.len());
        let chunk_start = end_at.checked_sub(chunk_dur).unwrap_or(end_at);

        // Keep contiguous callbacks phase-aligned without per-buffer timestamp tears.
        let contiguous = if self.pending_break {
            None
        } else {
            self.segments.back().map(|tail| {
            let tail_end = tail.end_at();
            let gap = if chunk_start >= tail_end {
                chunk_start.duration_since(tail_end)
            } else {
                tail_end.duration_since(chunk_start)
            };
            (gap <= MAX_CONTIGUOUS_GAP, tail_end)
            })
        };
        self.pending_break = false;

        match contiguous {
            Some((true, tail_end)) => {
                let split = self
                    .segments
                    .back()
                    .is_some_and(|tail| tail.samples.len() >= SEGMENT_SPLIT_SAMPLES);
                self.total_samples += pcm.len();
                if split {
                    self.segments.push_back(RefSegment {
                        start_at: tail_end,
                        samples: pcm,
                    });
                } else if let Some(tail) = self.segments.back_mut() {
                    tail.samples.extend_from_slice(&pcm);
                }
            }
            _ => {
                self.total_samples += pcm.len();
                self.segments.push_back(RefSegment {
                    start_at: chunk_start,
                    samples: pcm,
                });
            }
        }

        while self.total_samples > MAX_REF_SAMPLES && self.segments.len() > 1 {
            if let Some(old) = self.segments.pop_front() {
                self.total_samples = self.total_samples.saturating_sub(old.samples.len());
            }
        }
        if self.total_samples > MAX_REF_SAMPLES
            && let Some(front) = self.segments.front_mut()
        {
            let excess = self.total_samples - MAX_REF_SAMPLES;
            if excess < front.samples.len() {
                front.samples.drain(0..excess);
                front.start_at += samples_duration(excess);
                self.total_samples -= excess;
            }
        }
    }

    pub(crate) fn extract_window(
        &self,
        mic_start: Instant,
        mic_samples: usize,
        input_rate: u32,
    ) -> Option<(Vec<f32>, usize)> {
        if self.segments.is_empty() || mic_samples == 0 || input_rate == 0 {
            return None;
        }
        let mic_dur = Duration::from_secs_f64(mic_samples as f64 / input_rate as f64);
        let pre = Duration::from_millis(PRE_MS);
        let post = Duration::from_millis(POST_MS) + samples_duration(PRE_ALIGN_SAMPLES);
        let window_start = mic_start.checked_sub(pre).unwrap_or(mic_start);
        let actual_pre = mic_start.duration_since(window_start);
        let window_end = mic_start + mic_dur + post;
        let far = self.extract(window_start, window_end)?;
        let max_lag = duration_to_samples(actual_pre + Duration::from_millis(POST_MS));
        Some((far, max_lag))
    }

    pub(crate) fn extract(&self, window_start: Instant, window_end: Instant) -> Option<Vec<f32>> {
        if self.segments.is_empty() || window_end <= window_start {
            return None;
        }
        let out_len = duration_to_samples(window_end.duration_since(window_start));
        if out_len == 0 || out_len > MAX_REF_SAMPLES {
            return None;
        }
        let mut out = vec![0.0_f32; out_len];
        let mut copied = false;
        for seg in &self.segments {
            let seg_end = seg.end_at();
            if seg_end <= window_start || seg.start_at >= window_end {
                continue;
            }
            let overlap_start = seg.start_at.max(window_start);
            let overlap_end = seg_end.min(window_end);
            let src_idx = duration_to_samples(overlap_start.duration_since(seg.start_at));
            let dst_idx = duration_to_samples(overlap_start.duration_since(window_start));
            let count = duration_to_samples(overlap_end.duration_since(overlap_start))
                .min(seg.samples.len().saturating_sub(src_idx))
                .min(out_len.saturating_sub(dst_idx));
            if count > 0 {
                out[dst_idx..dst_idx + count].copy_from_slice(&seg.samples[src_idx..src_idx + count]);
                copied = true;
            }
        }
        if !copied || rms(&out) < MIN_REF_RMS {
            return None;
        }
        Some(out)
    }
}

pub(crate) struct EchoCanceller {
    weights: Vec<Vec<Cpx>>,
    power: Vec<f32>,
    last_offset: Option<usize>,
    warm: bool,
}

impl Default for EchoCanceller {
    fn default() -> Self {
        Self {
            weights: vec![vec![(0.0, 0.0); FFT_SIZE]; PARTITIONS],
            power: vec![0.0; FFT_SIZE],
            last_offset: None,
            warm: false,
        }
    }
}

impl EchoCanceller {
    pub(crate) fn process(
        &mut self,
        far_window: Option<&(Vec<f32>, usize)>,
        mic_raw: &[f32],
        input_rate: u32,
        vad_threshold: f32,
    ) -> EchoResult {
        let Some((far, max_lag)) = far_window else {
            return EchoResult::Passthrough;
        };
        if mic_raw.is_empty() || input_rate == 0 {
            return EchoResult::Passthrough;
        }
        let chunk_ms = (mic_raw.len() as u64).saturating_mul(1000) / input_rate as u64;
        if chunk_ms < MIN_CHUNK_MS {
            return EchoResult::Passthrough;
        }
        let mic = downsample_to_16k(mic_raw, input_rate);
        if mic.len() < BLOCK_SIZE * 4 {
            return EchoResult::Passthrough;
        }
        let Some((offset, psr)) = estimate_delay(&mic, far, *max_lag) else {
            return EchoResult::Passthrough;
        };
        if psr < MIN_DELAY_PSR {
            return EchoResult::Passthrough;
        }

        // Shift reference forward by PRE_ALIGN_SAMPLES so tap PRE_ALIGN_SAMPLES aligns with direct path.
        let ref_start = offset + PRE_ALIGN_SAMPLES;
        let pre_len = (PARTITIONS + 1) * BLOCK_SIZE;
        let mut x_preroll = vec![0.0_f32; pre_len];
        let pre_avail = ref_start.min(pre_len).min(far.len());
        if pre_avail > 0 && ref_start <= far.len() {
            x_preroll[pre_len - pre_avail..].copy_from_slice(&far[ref_start - pre_avail..ref_start]);
        }
        let mut x_aligned = vec![0.0_f32; mic.len()];
        let copy_len = far.len().saturating_sub(ref_start).min(mic.len());
        if copy_len > 0 {
            x_aligned[..copy_len].copy_from_slice(&far[ref_start..ref_start + copy_len]);
        }

        let can_warm_start = self.warm
            && self
                .last_offset
                .is_some_and(|prev| prev.abs_diff(offset) <= MAX_WARM_OFFSET_DRIFT);
        let mut cand_w = if can_warm_start {
            self.weights.clone()
        } else {
            vec![vec![(0.0, 0.0); FFT_SIZE]; PARTITIONS]
        };
        let mut cand_p = if can_warm_start {
            self.power.clone()
        } else {
            vec![0.0_f32; FFT_SIZE]
        };

        // Pass 1 adapts on the whole utterance so even the first syllable converges when cold.
        let (_, pass1_erle, _) = run_pbfdaf(&mic, &x_aligned, &x_preroll, &mut cand_w, &mut cand_p, true, 0.45);
        // Pass 2 refines output using the converged filter.
        let (clean, erle_db, double_talk_frac) =
            run_pbfdaf(&mic, &x_aligned, &x_preroll, &mut cand_w, &mut cand_p, pass1_erle < 10.0, 0.25);
        if erle_db < MIN_APPLY_ERLE_DB {
            return EchoResult::Passthrough;
        }

        if erle_db >= MIN_WEIGHT_UPDATE_ERLE_DB && double_talk_frac < 0.25 {
            self.weights = cand_w;
            self.power = cand_p;
            self.last_offset = Some(offset);
            self.warm = true;
        }

        if should_suppress(&clean, erle_db, vad_threshold) {
            EchoResult::Suppress
        } else {
            EchoResult::Keep(clean)
        }
    }
}

fn should_suppress(clean: &[f32], erle_db: f32, vad_threshold: f32) -> bool {
    if erle_db < MIN_SUPPRESS_ERLE_DB {
        return false;
    }
    // Drop whole utterances only when every residual block stays below VAD;
    // keep uncertain residuals for downstream STT and cross-source text dedup.
    clean.chunks(BLOCK_SIZE).all(|block| rms(block) < vad_threshold)
}

fn run_pbfdaf(
    mic: &[f32],
    far: &[f32],
    pre_roll: &[f32],
    weights: &mut [Vec<Cpx>],
    power: &mut [f32],
    adapt: bool,
    mu: f32,
) -> (Vec<f32>, f32, f32) {
    let blocks = mic.len() / BLOCK_SIZE;
    let mut clean = vec![0.0_f32; mic.len()];
    let mut x_prev = [0.0_f32; BLOCK_SIZE];
    let mut x_hist = vec![vec![(0.0_f32, 0.0_f32); FFT_SIZE]; PARTITIONS];
    let mut hist_head = 0usize;
    let mut fft_buf = vec![(0.0_f32, 0.0_f32); FFT_SIZE];
    let mut y_spec = vec![(0.0_f32, 0.0_f32); FFT_SIZE];
    let mut e_spec = vec![(0.0_f32, 0.0_f32); FFT_SIZE];
    let mut grad = vec![(0.0_f32, 0.0_f32); FFT_SIZE];

    // Prime filter history from preceding reference audio to avoid chunk-boundary bursts.
    if pre_roll.len() >= (PARTITIONS + 1) * BLOCK_SIZE {
        let base = pre_roll.len() - (PARTITIONS + 1) * BLOCK_SIZE;
        x_prev.copy_from_slice(&pre_roll[base..base + BLOCK_SIZE]);
        for p in 1..=PARTITIONS {
            let x_block = &pre_roll[base + p * BLOCK_SIZE..base + (p + 1) * BLOCK_SIZE];
            for i in 0..BLOCK_SIZE {
                fft_buf[i] = (x_prev[i], 0.0);
                fft_buf[BLOCK_SIZE + i] = (x_block[i], 0.0);
            }
            x_prev.copy_from_slice(x_block);
            fft_in_place(&mut fft_buf, false);
            hist_head = (hist_head + PARTITIONS - 1) % PARTITIONS;
            x_hist[hist_head].copy_from_slice(&fft_buf);
        }
    }

    let mut energy_y = 0.0_f64;
    let mut energy_e = 0.0_f64;
    let mut dt_blocks = 0usize;
    let mut active_blocks = 0usize;

    for block_idx in 0..blocks {
        let start = block_idx * BLOCK_SIZE;
        let y_block = &mic[start..start + BLOCK_SIZE];
        let x_block = &far[start..start + BLOCK_SIZE];

        for i in 0..BLOCK_SIZE {
            fft_buf[i] = (x_prev[i], 0.0);
            fft_buf[BLOCK_SIZE + i] = (x_block[i], 0.0);
        }
        x_prev.copy_from_slice(x_block);
        fft_in_place(&mut fft_buf, false);
        hist_head = (hist_head + PARTITIONS - 1) % PARTITIONS;
        x_hist[hist_head].copy_from_slice(&fft_buf);

        y_spec.fill((0.0, 0.0));
        for p in 0..PARTITIONS {
            let xp = &x_hist[(hist_head + p) % PARTITIONS];
            let wp = &weights[p];
            for m in 0..FFT_SIZE {
                y_spec[m] = c_add(y_spec[m], c_mul(wp[m], xp[m]));
            }
        }
        fft_in_place(&mut y_spec, true);

        let mut e_sq = 0.0_f64;
        let mut y_sq = 0.0_f64;
        for i in 0..BLOCK_SIZE {
            let yh = y_spec[BLOCK_SIZE + i].0;
            let y = y_block[i];
            let e = y - yh;
            clean[start + i] = e;
            y_sq += (y as f64) * (y as f64);
            e_sq += (e as f64) * (e as f64);
        }
        energy_y += y_sq;
        energy_e += e_sq;
        let rms_x = rms(x_block);
        let rms_y = (y_sq / BLOCK_SIZE as f64).sqrt() as f32;
        let rms_e = (e_sq / BLOCK_SIZE as f64).sqrt() as f32;

        if adapt && rms_x >= MIN_REF_RMS {
            active_blocks += 1;
            let cold = active_blocks == 1 && power.iter().all(|&v| v == 0.0);
            let mut avg_power = 0.0_f32;
            for m in 0..FFT_SIZE {
                let mut bin_p = 0.0_f32;
                for p in 0..PARTITIONS {
                    let xpm = x_hist[(hist_head + p) % PARTITIONS][m];
                    bin_p += xpm.0 * xpm.0 + xpm.1 * xpm.1;
                }
                // Seed power on the first active frame so step gain never overshoots.
                power[m] = if cold {
                    bin_p
                } else {
                    (0.85 * power[m] + 0.15 * bin_p).max(bin_p * 0.5)
                };
                avg_power += power[m];
            }
            avg_power /= FFT_SIZE as f32;
            let double_talk = rms_e > rms_y * 1.25 && rms_y > 0.015;
            if double_talk {
                dt_blocks += 1;
            }
            // Freeze adaptation on obvious divergence / loud double-talk spikes.
            if !double_talk {
                let step = mu;
                let reg = (0.05 * avg_power).max(1e-4);
                e_spec[..BLOCK_SIZE].fill((0.0, 0.0));
                for i in 0..BLOCK_SIZE {
                    e_spec[BLOCK_SIZE + i] = (clean[start + i], 0.0);
                }
                fft_in_place(&mut e_spec, false);
                for p in 0..PARTITIONS {
                    let xp = &x_hist[(hist_head + p) % PARTITIONS];
                    for m in 0..FFT_SIZE {
                        let prod = c_mul(c_conj(xp[m]), e_spec[m]);
                        let gain = step / (power[m] + reg);
                        grad[m] = (prod.0 * gain, prod.1 * gain);
                    }
                    fft_in_place(&mut grad, true);
                    grad[BLOCK_SIZE..].fill((0.0, 0.0));
                    fft_in_place(&mut grad, false);
                    let wp = &mut weights[p];
                    for m in 0..FFT_SIZE {
                        wp[m] = c_add(wp[m], grad[m]);
                    }
                }
            }
        }
    }

    let tail = blocks * BLOCK_SIZE;
    if tail < mic.len() {
        clean[tail..].copy_from_slice(&mic[tail..]);
    }
    let erle_db = if energy_e > 1e-12 && energy_y > 1e-12 {
        (10.0 * (energy_y / energy_e).log10()) as f32
    } else if energy_y > 1e-12 {
        40.0
    } else {
        0.0
    };
    let dt_frac = if active_blocks > 0 {
        dt_blocks as f32 / active_blocks as f32
    } else {
        0.0
    };
    (clean, erle_db, dt_frac)
}

fn estimate_delay(mic_16k: &[f32], far_16k: &[f32], max_lag_16k: usize) -> Option<(usize, f32)> {
    let mut mic_4k = decimate_preemph(mic_16k, DELAY_DECIM);
    let mut far_4k = decimate_preemph(far_16k, DELAY_DECIM);
    let max_lag = max_lag_16k / DELAY_DECIM;
    if mic_4k.len() < 64 || far_4k.len() <= max_lag + 64 {
        return None;
    }
    // Cap correlation window to the highest-energy ~8.2 s slice of very long chunks.
    if mic_4k.len() > MAX_DELAY_FRAMES_4K {
        let mut best_start = 0usize;
        let mut best_energy = -1.0_f32;
        let step = 4_000usize;
        let mut start = 0usize;
        while start + MAX_DELAY_FRAMES_4K <= mic_4k.len() {
            let e: f32 = mic_4k[start..start + MAX_DELAY_FRAMES_4K]
                .iter()
                .map(|s| s * s)
                .sum();
            if e > best_energy {
                best_energy = e;
                best_start = start;
            }
            start += step;
        }
        let far_end = (best_start + MAX_DELAY_FRAMES_4K + max_lag).min(far_4k.len());
        mic_4k = mic_4k[best_start..best_start + MAX_DELAY_FRAMES_4K].to_vec();
        far_4k = far_4k[best_start..far_end].to_vec();
    }
    let search_len = max_lag.min(far_4k.len().saturating_sub(mic_4k.len()));
    if search_len == 0 {
        return None;
    }

    let fft_len = far_4k.len().max(mic_4k.len() + search_len).next_power_of_two();
    let mut m_buf = vec![(0.0_f32, 0.0_f32); fft_len];
    let mut f_buf = vec![(0.0_f32, 0.0_f32); fft_len];
    for (i, &s) in mic_4k.iter().enumerate() {
        m_buf[i] = (s, 0.0);
    }
    for (i, &s) in far_4k.iter().enumerate() {
        f_buf[i] = (s, 0.0);
    }
    fft_in_place(&mut m_buf, false);
    fft_in_place(&mut f_buf, false);

    // Beta-PHAT weighting sharpens the direct acoustic path without blowing up silent bins.
    let min_bin = (fft_len * 100 / 4_000).max(1);
    let max_bin = (fft_len * 1_850 / 4_000).min(fft_len / 2);
    let mut cross = vec![(0.0_f32, 0.0_f32); fft_len];
    for k in min_bin..=max_bin {
        let c = c_mul(f_buf[k], c_conj(m_buf[k]));
        let mag = (c.0 * c.0 + c.1 * c.1).sqrt();
        let w = if mag > 1e-9 { mag.powf(-0.75) } else { 0.0 };
        let weighted = (c.0 * w, c.1 * w);
        cross[k] = weighted;
        if k > 0 && k < fft_len / 2 {
            cross[fft_len - k] = c_conj(weighted);
        }
    }
    fft_in_place(&mut cross, true);

    let mut best_lag = 0usize;
    let mut best_abs = 0.0_f32;
    for (lag, &val) in cross.iter().enumerate().take(search_len + 1) {
        let a = val.0.abs();
        if a > best_abs {
            best_abs = a;
            best_lag = lag;
        }
    }
    let mut floor_sq = 0.0_f64;
    let mut floor_count = 0usize;
    for (lag, &val) in cross.iter().enumerate().take(search_len + 1) {
        if lag.abs_diff(best_lag) > 8 {
            let v = val.0 as f64;
            floor_sq += v * v;
            floor_count += 1;
        }
    }
    let floor_rms = if floor_count > 0 {
        (floor_sq / floor_count as f64).sqrt() as f32
    } else {
        1e-9
    };
    let psr = best_abs / floor_rms.max(1e-9);
    Some((best_lag * DELAY_DECIM, psr))
}

fn decimate_preemph(samples: &[f32], factor: usize) -> Vec<f32> {
    let out_len = samples.len() / factor;
    let mut out = Vec::with_capacity(out_len);
    let mut prev = 0.0_f32;
    for chunk in samples.chunks_exact(factor) {
        let avg = chunk.iter().copied().sum::<f32>() / factor as f32;
        out.push(avg - 0.85 * prev);
        prev = avg;
    }
    out
}

pub(crate) fn downsample_to_16k(samples: &[f32], input_rate: u32) -> Vec<f32> {
    if samples.is_empty() {
        return Vec::new();
    }
    if input_rate == SAMPLE_RATE {
        return samples.to_vec();
    }
    let ratio = input_rate as f64 / SAMPLE_RATE as f64;
    let out_len = ((samples.len() as f64) / ratio).floor().max(1.0) as usize;
    let mut out = Vec::with_capacity(out_len);
    if input_rate > SAMPLE_RATE {
        // Box-average each input interval to prevent aliasing above 8 kHz.
        for i in 0..out_len {
            let start = i as f64 * ratio;
            let end = (start + ratio).min(samples.len() as f64);
            let s0 = start.floor() as usize;
            let s1 = end.ceil() as usize;
            let mut sum = 0.0_f64;
            let mut weight = 0.0_f64;
            for idx in s0..s1.min(samples.len()) {
                let lo = start.max(idx as f64);
                let hi = end.min((idx + 1) as f64);
                let w = (hi - lo).max(0.0);
                sum += samples[idx] as f64 * w;
                weight += w;
            }
            out.push(if weight > 0.0 { (sum / weight) as f32 } else { 0.0 });
        }
    } else {
        for i in 0..out_len {
            let pos = i as f64 * ratio;
            let idx = pos.floor() as usize;
            let frac = (pos - idx as f64) as f32;
            let a = *samples.get(idx).unwrap_or(&0.0);
            let b = *samples.get(idx + 1).unwrap_or(&a);
            out.push(a + (b - a) * frac);
        }
    }
    out
}

pub(crate) fn f32_to_i16(samples: &[f32]) -> Vec<i16> {
    samples
        .iter()
        .map(|s| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
        .collect()
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&s| (s as f64) * (s as f64)).sum();
    (sum / samples.len() as f64).sqrt() as f32
}

fn samples_duration(count: usize) -> Duration {
    Duration::from_secs_f64(count as f64 / SAMPLE_RATE as f64)
}

fn duration_to_samples(dur: Duration) -> usize {
    (dur.as_secs_f64() * SAMPLE_RATE as f64).round() as usize
}

#[inline]
fn c_add(a: Cpx, b: Cpx) -> Cpx {
    (a.0 + b.0, a.1 + b.1)
}

#[inline]
fn c_mul(a: Cpx, b: Cpx) -> Cpx {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

#[inline]
fn c_conj(a: Cpx) -> Cpx {
    (a.0, -a.1)
}

fn fft_in_place(buf: &mut [Cpx], inverse: bool) {
    let n = buf.len();
    debug_assert!(n.is_power_of_two());
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            buf.swap(i, j);
        }
    }
    let sign = if inverse { 1.0_f32 } else { -1.0_f32 };
    let mut len = 2usize;
    while len <= n {
        let half = len / 2;
        let ang = sign * 2.0 * PI / len as f32;
        let w_step = (ang.cos(), ang.sin());
        let mut start = 0usize;
        while start < n {
            let mut w = (1.0_f32, 0.0_f32);
            for k in 0..half {
                let u = buf[start + k];
                let v = c_mul(buf[start + k + half], w);
                buf[start + k] = (u.0 + v.0, u.1 + v.1);
                buf[start + half + k] = (u.0 - v.0, u.1 - v.1);
                w = c_mul(w, w_step);
            }
            start += len;
        }
        len <<= 1;
    }
    if inverse {
        let inv = 1.0 / n as f32;
        for sample in buf.iter_mut() {
            sample.0 *= inv;
            sample.1 *= inv;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speech_like(seed: u64, len: usize) -> Vec<f32> {
        let mut state = seed;
        let mut lp = 0.0_f32;
        let mut out = Vec::with_capacity(len);
        for i in 0..len {
            // Pseudo-noise shaped with speech-like amplitude modulation and formant warmth.
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let white = ((state >> 40) as f32 / (1u32 << 24) as f32) * 2.0 - 1.0;
            let t = i as f32 / SAMPLE_RATE as f32;
            let syll = (0.5 + 0.5 * (2.0 * PI * 3.5 * t).sin()).powf(0.7);
            let f0 = 130.0 + (seed % 11) as f32 * 14.0;
            let tone = 0.4 * (2.0 * PI * (f0 + 35.0 * (2.0 * PI * (1.0 + (seed % 5) as f32 * 0.25) * t).sin()) * t).sin();
            lp = 0.72 * lp + 0.28 * (white + tone);
            out.push((lp * syll * 0.45).clamp(-1.0, 1.0));
        }
        out
    }

    fn convolve(input: &[f32], ir: &[f32]) -> Vec<f32> {
        let mut out = vec![0.0_f32; input.len()];
        for (n, dst) in out.iter_mut().enumerate() {
            let mut sum = 0.0_f32;
            for (k, &h) in ir.iter().enumerate() {
                if n >= k {
                    sum += input[n - k] * h;
                }
            }
            *dst = sum;
        }
        out
    }

    #[test]
    fn fft_round_trips_accurately() {
        let orig: Vec<f32> = (0..512).map(|i| (i as f32 * 0.13).sin()).collect();
        let mut buf: Vec<Cpx> = orig.iter().map(|&x| (x, 0.0)).collect();
        fft_in_place(&mut buf, false);
        fft_in_place(&mut buf, true);
        for (a, b) in orig.iter().zip(buf.iter()) {
            assert!((a - b.0).abs() < 1e-4, "mismatch {a} vs {}", b.0);
            assert!(b.1.abs() < 1e-4);
        }
    }

    #[test]
    fn suppresses_delayed_reverberant_echo_and_negative_clock_skew() {
        let far = speech_like(42, 16_000 * 4);
        let mut ir = vec![0.0_f32; 400];
        ir[0] = 0.65;
        ir[64] = -0.28;
        ir[180] = 0.15;
        ir[320] = 0.08;
        let echoed = convolve(&far, &ir);

        // Test both positive acoustic delay (+180 ms) and negative clock skew (-90 ms).
        for skew_ms in [180_i64, -90_i64] {
            let mut echo_ref = EchoRef::default();
            let base = Instant::now();
            for chunk in (0..far.len()).step_by(512) {
                let end = (chunk + 512).min(far.len());
                echo_ref.push(base + samples_duration(end), &far[chunk..end], SAMPLE_RATE);
            }
            let mic_slice = &echoed[8_000..8_000 + 16_000 * 2];
            let mic_start = if skew_ms >= 0 {
                base + samples_duration(8_000) + Duration::from_millis(skew_ms as u64)
            } else {
                base + samples_duration(8_000) - Duration::from_millis((-skew_ms) as u64)
            };
            let mut aec = EchoCanceller::default();
            let far_win = echo_ref.extract_window(mic_start, mic_slice.len(), SAMPLE_RATE);
            let result = aec.process(far_win.as_ref(), mic_slice, SAMPLE_RATE, 0.015);
            assert_eq!(result, EchoResult::Suppress, "failed to suppress skew={skew_ms}ms");
        }
    }

    #[test]
    fn suppresses_mild_nonlinear_speaker_echo() {
        let far = speech_like(7, 16_000 * 4);
        let distorted: Vec<f32> = far.iter().map(|&x| (x * 1.4).tanh() * 0.55).collect();
        let mut echo_ref = EchoRef::default();
        let base = Instant::now();
        echo_ref.push(base + samples_duration(far.len()), &far, SAMPLE_RATE);
        let mut aec = EchoCanceller::default();
        let mic = &distorted[4_000..4_000 + 16_000 * 2];
        let mic_start = base + samples_duration(4_000) + Duration::from_millis(120);
        let far_win = echo_ref.extract_window(mic_start, mic.len(), SAMPLE_RATE);
        let res = aec.process(far_win.as_ref(), mic, SAMPLE_RATE, 0.015);
        assert_eq!(res, EchoResult::Suppress);
    }

    #[test]
    fn preserves_very_short_quiet_barge_in_during_loud_echo() {
        let far = speech_like(19, 16_000 * 4);
        let near_full = speech_like(777, 16_000 * 4);
        let delay_samples = 16_000 * 140 / 1000;
        let mut mic = vec![0.0_f32; 16_000 * 2];
        for i in 0..mic.len() {
            let echo = far[4_000 + i] * 0.7;
            // Very short 64 ms quiet user interjection inside a 2-second loud echo.
            let barge = if (16_000..16_000 + 1_024).contains(&i) {
                near_full[i] * 0.22
            } else {
                0.0
            };
            mic[i] = echo + barge;
        }
        let mut echo_ref = EchoRef::default();
        let base = Instant::now();
        echo_ref.push(base + samples_duration(far.len()), &far, SAMPLE_RATE);
        let mut aec = EchoCanceller::default();
        let mic_start = base + samples_duration(4_000 + delay_samples);
        let far_win = echo_ref.extract_window(mic_start, mic.len(), SAMPLE_RATE);
        let res = aec.process(far_win.as_ref(), &mic, SAMPLE_RATE, 0.015);
        assert!(
            !matches!(res, EchoResult::Suppress),
            "very short quiet barge-in was wrongly dropped: {res:?}"
        );
        if let EchoResult::Keep(clean) = res {
            let echo_region_rms = rms(&clean[2_000..12_000]);
            let barge_region_rms = rms(&clean[16_000..17_024]);
            assert!(
                barge_region_rms > echo_region_rms * 2.0,
                "short barge-in not preserved relative to echo: barge={barge_region_rms}, echo={echo_region_rms}"
            );
        }
    }

    #[test]
    fn break_continuity_and_oversized_push_keep_reference_bounded() {
        let mut echo_ref = EchoRef::default();
        let base = Instant::now();
        echo_ref.push(base + Duration::from_secs(1), &vec![0.2_f32; SAMPLE_RATE as usize], SAMPLE_RATE);
        echo_ref.break_continuity();
        echo_ref.push(base + Duration::from_secs(2), &vec![0.3_f32; SAMPLE_RATE as usize], SAMPLE_RATE);
        assert_eq!(echo_ref.segments.len(), 2);

        let huge = vec![0.1_f32; MAX_REF_SAMPLES + 4_000];
        echo_ref.push(base + Duration::from_secs(25), &huge, SAMPLE_RATE);
        assert_eq!(echo_ref.total_samples, MAX_REF_SAMPLES);
    }

    #[test]
    fn preserves_quiet_short_barge_in_during_loud_echo() {
        let far = speech_like(11, 16_000 * 4);
        let near_full = speech_like(999, 16_000 * 4);
        let delay_samples = 16_000 * 140 / 1000;
        let mut mic = vec![0.0_f32; 16_000 * 2];
        for i in 0..mic.len() {
            let echo = far[4_000 + i] * 0.7;
            // Quiet 300 ms user interjection inside a 2-second loud echo.
            let barge = if (16_000..16_000 + 4_800).contains(&i) {
                near_full[i] * 0.35
            } else {
                0.0
            };
            mic[i] = echo + barge;
        }
        let mut echo_ref = EchoRef::default();
        let base = Instant::now();
        echo_ref.push(base + samples_duration(far.len()), &far, SAMPLE_RATE);
        let mut aec = EchoCanceller::default();
        let mic_start = base + samples_duration(4_000 + delay_samples);
        let far_win = echo_ref.extract_window(mic_start, mic.len(), SAMPLE_RATE);
        let res = aec.process(far_win.as_ref(), &mic, SAMPLE_RATE, 0.015);
        let EchoResult::Keep(clean) = res else {
            panic!("quiet short barge-in was wrongly dropped: {res:?}");
        };
        let echo_region_rms = rms(&clean[2_000..12_000]);
        let barge_region_rms = rms(&clean[16_500..20_500]);
        assert!(
            barge_region_rms > echo_region_rms * 2.0,
            "barge-in not preserved relative to echo: barge={barge_region_rms}, echo={echo_region_rms}"
        );
    }

    #[test]
    fn passes_through_unrelated_speech_and_missing_reference() {
        let far = speech_like(123, 16_000 * 4);
        let unrelated = speech_like(456, 16_000 * 2);
        let base = Instant::now();
        let mut echo_ref = EchoRef::default();
        let mut aec = EchoCanceller::default();
        // Missing reference.
        assert_eq!(
            aec.process(None, &unrelated, SAMPLE_RATE, 0.015),
            EchoResult::Passthrough
        );
        // Unrelated simultaneous speech.
        echo_ref.push(base + samples_duration(far.len()), &far, SAMPLE_RATE);
        let far_win = echo_ref.extract_window(base + Duration::from_millis(200), unrelated.len(), SAMPLE_RATE);
        assert_eq!(
            aec.process(far_win.as_ref(), &unrelated, SAMPLE_RATE, 0.015),
            EchoResult::Passthrough
        );
    }

    #[test]
    fn downsamples_48k_and_preserves_bounded_reference() {
        let mut echo_ref = EchoRef::default();
        let base = Instant::now();
        let tone_48k = vec![0.25_f32; 48_000];
        for sec in 0..20u64 {
            echo_ref.push(base + Duration::from_secs(sec + 1), &tone_48k, 48_000);
        }
        assert!(echo_ref.total_samples <= MAX_REF_SAMPLES);
        let recent = echo_ref.extract(base + Duration::from_secs(18), base + Duration::from_secs(19));
        assert!(recent.is_some());
        assert!((recent.unwrap().len() as i64 - 16_000).abs() <= 2);
        echo_ref.clear();
        assert!(echo_ref.extract(base + Duration::from_secs(18), base + Duration::from_secs(19)).is_none());
    }

    #[test]
    fn suppresses_cross_rate_echo_with_callback_jitter() {
        // Simulate realistic 48 kHz speaker output -> 65 ms room reverb -> 44.1 kHz mic capture.
        let mut far_48k_scaled = Vec::with_capacity(48_000 * 4);
        let src_16k = speech_like(2026, 16_000 * 4);
        for i in 0..(48_000 * 4) {
            let pos = i as f64 / 3.0;
            let idx = pos.floor() as usize;
            let frac = (pos - idx as f64) as f32;
            let a = src_16k.get(idx).copied().unwrap_or(0.0);
            let b = src_16k.get(idx + 1).copied().unwrap_or(a);
            far_48k_scaled.push(a + (b - a) * frac);
        }
        let mut echo_ref = EchoRef::default();
        let base = Instant::now();
        let mut pos = 0usize;
        let mut chunk_idx = 0usize;
        while pos < far_48k_scaled.len() {
            let end = (pos + 960).min(far_48k_scaled.len()); // 20 ms chunks
            let jitter_ms = if chunk_idx % 2 == 0 { 3 } else { 0 };
            let end_at = base
                + Duration::from_secs_f64(end as f64 / 48_000.0)
                + Duration::from_millis(jitter_ms);
            echo_ref.push(end_at, &far_48k_scaled[pos..end], 48_000);
            pos = end;
            chunk_idx += 1;
        }
        let mut ir = vec![0.0_f32; 960]; // 60 ms reverb tail at 16 kHz
        ir[0] = 0.55;
        ir[96] = -0.22;
        ir[280] = 0.14;
        ir[640] = -0.08;
        ir[920] = 0.04;
        let echoed_16k = convolve(&src_16k, &ir);
        // Resample 2s echo chunk to 44.1 kHz to emulate mismatched mic hardware clock rate.
        let mic_start_16 = 8_000usize;
        let mic_len_44k = 44_100 * 2;
        let mut mic_44k = Vec::with_capacity(mic_len_44k);
        for i in 0..mic_len_44k {
            let p = mic_start_16 as f64 + i as f64 * (16_000.0 / 44_100.0);
            let idx = p.floor() as usize;
            let frac = (p - idx as f64) as f32;
            let a = echoed_16k.get(idx).copied().unwrap_or(0.0);
            let b = echoed_16k.get(idx + 1).copied().unwrap_or(a);
            mic_44k.push(a + (b - a) * frac);
        }
        let mic_start = base + samples_duration(mic_start_16) + Duration::from_millis(165);
        let far_win = echo_ref.extract_window(mic_start, mic_44k.len(), 44_100);
        let mut aec = EchoCanceller::default();
        let res = aec.process(far_win.as_ref(), &mic_44k, 44_100, 0.015);
        assert_eq!(res, EchoResult::Suppress);
    }

    #[test]
    fn loud_double_talk_does_not_corrupt_subsequent_echo_suppression() {
        let far = speech_like(31, 16_000 * 8);
        let near = speech_like(88, 16_000 * 2);
        let mut ir = vec![0.0_f32; 240];
        ir[0] = 0.6;
        ir[80] = -0.2;
        let echoed = convolve(&far, &ir);
        let mut echo_ref = EchoRef::default();
        let base = Instant::now();
        echo_ref.push(base + samples_duration(far.len()), &far, SAMPLE_RATE);
        let mut aec = EchoCanceller::default();
        let delay = Duration::from_millis(110);

        // Chunk 1: pure echo warms up the filter.
        let c1 = &echoed[8_000..40_000];
        let w1 = echo_ref.extract_window(base + samples_duration(8_000) + delay, c1.len(), SAMPLE_RATE);
        assert_eq!(aec.process(w1.as_ref(), c1, SAMPLE_RATE, 0.015), EchoResult::Suppress);
        assert!(aec.warm);

        // Chunk 2: loud near-end user talks over the echo; must keep user speech and protect weights.
        let mut c2 = echoed[48_000..80_000].to_vec();
        for (dst, &s) in c2.iter_mut().zip(near.iter()) {
            *dst += s * 1.4;
        }
        let w2 = echo_ref.extract_window(base + samples_duration(48_000) + delay, c2.len(), SAMPLE_RATE);
        let r2 = aec.process(w2.as_ref(), &c2, SAMPLE_RATE, 0.015);
        assert!(
            matches!(r2, EchoResult::Passthrough | EchoResult::Keep(_)),
            "loud double-talk was wrongly suppressed: {r2:?}"
        );

        // Chunk 3: pure echo again must still be suppressed cleanly.
        let c3 = &echoed[88_000..120_000];
        let w3 = echo_ref.extract_window(base + samples_duration(88_000) + delay, c3.len(), SAMPLE_RATE);
        assert_eq!(aec.process(w3.as_ref(), c3, SAMPLE_RATE, 0.015), EchoResult::Suppress);
    }
}
