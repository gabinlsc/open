//! Le son, en stéréo 32 bits flottants, à sa fréquence d'origine et à l'échantillon près.

use std::ffi::c_int;
use std::path::Path;
use std::ptr;

use ffmpeg_sys_next as sys;
use openvids_core::Time;

use crate::ff::{self, Codec, EAGAIN, Input, Packet, RawFrame, check, from_time, to_time};
use crate::{MediaError, Result};

/// Longueur d'un bloc, en échantillons.
pub const CHUNK: usize = 32_768;

/// Un bloc de son : gauche et droite entrelacées, `2 × CHUNK` valeurs.
pub type Chunk = Vec<f32>;

pub struct AudioReader {
    input: Input,
    codec: Codec,
    stream: c_int,
    tb: sys::AVRational,
    start: Time,
    pub rate: u32,
    channels: usize,
    swr: Resampler,
    packet: Packet,
    frame: RawFrame,
    /// Échantillons décodés, pas encore rendus, et position du premier.
    ready: Vec<f32>,
    at: i64,
    /// Bloc que la lecture continue donnera ensuite.
    expected: Option<i64>,
    ended: bool,
    draining: bool,
    /// Position du tout premier paquet et taille des paquets : sert à corriger les dates arrondies à la milliseconde.
    grid: Option<(i64, i64)>,
}

struct Resampler(*mut sys::SwrContext, (c_int, c_int, c_int));
unsafe impl Send for Resampler {}
impl Drop for Resampler {
    fn drop(&mut self) {
        unsafe { sys::swr_free(&mut self.0) }
    }
}

impl AudioReader {
    pub fn open(path: &Path) -> Result<AudioReader> {
        let input = Input::open(path)?;
        let s = input.best(sys::AVMediaType::AVMEDIA_TYPE_AUDIO).ok_or(MediaError::Unsupported)?;
        unsafe {
            for other in input.streams() {
                (**other).discard =
                    if *other == s { sys::AVDiscard::AVDISCARD_DEFAULT } else { sys::AVDiscard::AVDISCARD_ALL };
            }
            let par = (*s).codecpar;
            let dec = sys::avcodec_find_decoder((*par).codec_id);
            if dec.is_null() || (*par).sample_rate <= 0 {
                return Err(MediaError::Unsupported);
            }
            let codec = Codec(sys::avcodec_alloc_context3(dec));
            if codec.0.is_null() {
                return Err(MediaError::Memory);
            }
            check(sys::avcodec_parameters_to_context(codec.0, par))?;
            (*codec.0).pkt_timebase = (*s).time_base;
            check(sys::avcodec_open2(codec.0, dec, ptr::null_mut()))?;
            let mut reader = AudioReader {
                start: input.start(),
                stream: (*s).index,
                tb: (*s).time_base,
                rate: (*par).sample_rate as u32,
                channels: if (*par).ch_layout.nb_channels == 1 { 1 } else { 2 },
                input,
                codec,
                swr: Resampler(ptr::null_mut(), (0, 0, 0)),
                packet: Packet::new()?,
                frame: RawFrame::new()?,
                ready: Vec::new(),
                at: 0,
                expected: None,
                ended: false,
                draining: false,
                grid: None,
            };
            reader.measure()?;
            Ok(reader)
        }
    }

    /// Décode les premiers paquets pour connaître la grille : le tout premier peut être amputé de son amorce, le
    /// deuxième a la taille de tous les autres.
    fn measure(&mut self) -> Result<()> {
        if self.seek(0).is_err() || self.ended {
            self.expected = None;
            return Ok(());
        }
        let first = self.at + (self.ready.len() / 2) as i64;
        self.decode()?;
        let size = self.at + (self.ready.len() / 2) as i64 - first;
        self.grid = (size > 0 && !self.ended).then_some((first, size));
        Ok(())
    }

    /// Le bloc numéro `k`. Au-delà des bords : du silence.
    pub fn chunk(&mut self, k: i64) -> Result<Chunk> {
        let from = k.saturating_mul(CHUNK as i64);
        let to = from.saturating_add(CHUNK as i64);
        if to <= 0 {
            return Ok(vec![0.0; CHUNK * 2]);
        }
        if self.expected != Some(k) {
            self.seek(from)?;
        }
        while !self.ended && self.at + (self.ready.len() / 2) as i64 <= to {
            self.decode()?;
        }
        let mut out = vec![0.0; CHUNK * 2];
        let have = self.at + (self.ready.len() / 2) as i64;
        let (a, b) = (from.max(self.at), to.min(have));
        if a < b {
            let src = (a - self.at) as usize * 2..(b - self.at) as usize * 2;
            let dst = (a - from) as usize * 2..(b - from) as usize * 2;
            if let (Some(s), Some(d)) = (self.ready.get(src), out.get_mut(dst)) {
                d.copy_from_slice(s);
            }
        }
        // Ce qui est rendu ne resservira pas.
        let drop = ((to - self.at).max(0) as usize * 2).min(self.ready.len());
        self.ready.drain(..drop);
        self.at += (drop / 2) as i64;
        self.expected = Some(k + 1);
        Ok(out)
    }

    fn seek(&mut self, sample: i64) -> Result<()> {
        self.ready.clear();
        self.ended = false;
        self.draining = false;
        self.at = i64::MIN;
        // Les codecs ont besoin d'un peu d'élan : l'AAC et l'Opus mélangent des paquets voisins.
        let run_up = Time::from_samples(sample, self.rate) - Time::millis(200);
        unsafe {
            let code = if run_up <= Time::ZERO {
                sys::avformat_seek_file(self.input.0, self.stream, i64::MIN, i64::MIN, i64::MAX, 0)
            } else {
                let ts = from_time(run_up + self.start, self.tb);
                sys::av_seek_frame(self.input.0, self.stream, ts, sys::AVSEEK_FLAG_BACKWARD as c_int)
            };
            // Un fichier brut sans index se relit depuis le début.
            if code < 0 {
                check(sys::av_seek_frame(self.input.0, self.stream, 0, sys::AVSEEK_FLAG_BYTE as c_int))?;
            }
            sys::avcodec_flush_buffers(self.codec.0);
        }
        // Première date connue : on lit jusqu'à avoir une position.
        while self.at == i64::MIN && !self.ended {
            self.decode()?;
        }
        if self.at == i64::MIN {
            self.at = sample;
        }
        Ok(())
    }

    fn decode(&mut self) -> Result<()> {
        let mut bad = 0;
        loop {
            unsafe {
                let code = sys::avcodec_receive_frame(self.codec.0, self.frame.0);
                if code >= 0 {
                    self.append()?;
                    return Ok(());
                }
                if code == sys::AVERROR_EOF || self.draining {
                    self.ended = true;
                    return Ok(());
                }
                if code != EAGAIN {
                    bad += 1;
                    if bad > 500 {
                        return Err(ff::err(code));
                    }
                }
                if sys::av_read_frame(self.input.0, self.packet.0) < 0 {
                    self.draining = true;
                    sys::avcodec_send_packet(self.codec.0, ptr::null());
                    continue;
                }
                if (*self.packet.0).stream_index == self.stream {
                    let sent = sys::avcodec_send_packet(self.codec.0, self.packet.0);
                    if sent < 0 && sent != EAGAIN {
                        bad += 1;
                        if bad > 500 {
                            self.packet.clear();
                            return Err(ff::err(sent));
                        }
                    }
                }
                self.packet.clear();
            }
        }
    }

    /// Ajoute l'image de son décodée au tampon, à sa place exacte.
    unsafe fn append(&mut self) -> Result<()> {
        unsafe {
            let f = &*self.frame.0;
            let n = f.nb_samples.max(0) as usize;
            if n == 0 {
                return Ok(());
            }
            let pts = if f.best_effort_timestamp != sys::AV_NOPTS_VALUE { f.best_effort_timestamp } else { f.pts };
            let have = self.at.saturating_add((self.ready.len() / 2) as i64);
            let mut pos = if pts == sys::AV_NOPTS_VALUE {
                if self.at == i64::MIN { 0 } else { have }
            } else {
                let t = to_time(pts, self.tb) - self.start;
                (t + Time(1)).samples(self.rate)
            };
            // MKV et WebM arrondissent les dates à la milliseconde : on les remet sur la grille des paquets.
            let slack = i64::from(self.rate) / 900;
            if let Some((origin, size)) = self.grid {
                let k = (pos - origin + size.div_euclid(2)).div_euclid(size);
                if (pos - (origin + k * size)).abs() <= slack {
                    pos = origin + k * size;
                }
            } else if self.at == i64::MIN && pos.abs() <= slack {
                pos = 0;
            }
            let samples = self.convert(n)?;
            if self.at == i64::MIN {
                self.at = pos;
                self.ready.clear();
            } else if (pos - have).abs() > slack.max(64) {
                if pos > have {
                    // Un trou dans l'enregistrement : du silence, borné pour qu'une date folle ne remplisse pas la mémoire.
                    let gap = (pos - have).min(i64::from(self.rate) * 600) as usize;
                    self.ready.resize(self.ready.len() + gap * 2, 0.0);
                } else {
                    let back = ((have - pos) as usize * 2).min(self.ready.len());
                    self.ready.truncate(self.ready.len() - back);
                }
            }
            self.ready.extend_from_slice(&samples);
            Ok(())
        }
    }

    unsafe fn convert(&mut self, n: usize) -> Result<Vec<f32>> {
        unsafe {
            let f = &*self.frame.0;
            let shape = (f.format, f.sample_rate, f.ch_layout.nb_channels);
            if self.swr.0.is_null() || self.swr.1 != shape {
                sys::swr_free(&mut self.swr.0);
                let mut out: sys::AVChannelLayout = std::mem::zeroed();
                sys::av_channel_layout_default(&mut out, self.channels as c_int);
                check(sys::swr_alloc_set_opts2(
                    &mut self.swr.0,
                    &out,
                    sys::AVSampleFormat::AV_SAMPLE_FMT_FLT,
                    self.rate as c_int,
                    &f.ch_layout,
                    std::mem::transmute::<c_int, sys::AVSampleFormat>(f.format),
                    f.sample_rate,
                    0,
                    ptr::null_mut(),
                ))?;
                check(sys::swr_init(self.swr.0))?;
                self.swr.1 = shape;
            }
            let room = n * 2 + 256;
            let mut out = vec![0f32; room * self.channels];
            let mut planes = [out.as_mut_ptr() as *mut u8];
            let got = check(sys::swr_convert(
                self.swr.0,
                planes.as_mut_ptr(),
                room as c_int,
                f.extended_data as *const *const u8,
                n as c_int,
            ))? as usize;
            out.truncate(got * self.channels);
            for v in &mut out {
                if !v.is_finite() {
                    *v = 0.0;
                }
            }
            if self.channels == 1 {
                out = out.iter().flat_map(|&v| [v, v]).collect();
            }
            Ok(out)
        }
    }
}

/// Forme d'onde : pour chaque centième de seconde, le plus bas et le plus haut des deux voies, sur 8 bits signés.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peaks {
    /// Valeurs par seconde.
    pub per_second: u32,
    /// Paires (bas, haut).
    pub data: Vec<i8>,
}

pub fn peaks(path: &Path, length: Time, go: &dyn Fn(f64) -> bool) -> Result<Peaks> {
    const PER: u32 = 100;
    let mut r = AudioReader::open(path)?;
    let rate = i64::from(r.rate);
    let total = length.samples(r.rate).max(1);
    let count = (total * i64::from(PER) / rate + 1).max(1) as usize;
    let mut low = vec![0f32; count];
    let mut high = vec![0f32; count];
    let mut k = 0;
    while k * (CHUNK as i64) < total {
        if !go((k * CHUNK as i64) as f64 / total as f64) {
            return Err(MediaError::Codec("arrêté".into()));
        }
        for (i, s) in r.chunk(k)?.chunks_exact(2).enumerate() {
            let at = ((k * CHUNK as i64 + i as i64) * i64::from(PER) / rate) as usize;
            if let (Some(l), Some(h), &[a, b]) = (low.get_mut(at), high.get_mut(at), s) {
                *l = l.min(a).min(b);
                *h = h.max(a).max(b);
            }
        }
        k += 1;
    }
    let q = |v: f32| (v * 127.0).round().clamp(-127.0, 127.0) as i8;
    Ok(Peaks { per_second: PER, data: low.iter().zip(&high).flat_map(|(&l, &h)| [q(l), q(h)]).collect() })
}
