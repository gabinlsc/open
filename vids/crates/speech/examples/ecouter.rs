//! Transcrit un WAV mono 16 kHz en 16 bits : `ecouter <dossier des modèles> <fichier.wav> [langue]`.
use openvids_core::{Time, subtitles};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().collect();
    let (Some(model), Some(file)) = (a.get(1), a.get(2)) else {
        return Err("ecouter <dossier des modèles> <wav> [langue]".into());
    };
    let raw = std::fs::read(file)?;
    let sound: Vec<f32> = raw
        .get(44..)
        .unwrap_or(&[])
        .chunks_exact(2)
        .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0)
        .collect();
    let mut l = openvids_speech::Listener::open(model.as_ref(), a.get(3).cloned())?;
    let words = l.listen(&sound, Time::ZERO, |_| true)?.unwrap_or_default();
    println!("langue : {:?}", l.language());
    print!("{}", subtitles::srt(&subtitles::lay_out(&words)));
    Ok(())
}
