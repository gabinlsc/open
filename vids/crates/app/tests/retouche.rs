//! L'aller-retour avec OpenPics, côté moteur.

#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use openvids_app::studio::{Dirs, Out, Studio};
use openvids_core::Time;
use openvids_media::write_ocv;

#[derive(Default)]
struct Ear(Mutex<Vec<&'static str>>);

impl Out for Ear {
    fn event(&self, name: &'static str, _: serde_json::Value) {
        self.0.lock().unwrap().push(name);
    }
    fn redraw(&self) {}
}

#[test]
fn a_picture_saved_at_once_is_still_noticed() {
    let dir = tempfile::tempdir().unwrap();
    let at = |n: &str| dir.path().join(n);
    let ear = Arc::new(Ear::default());
    let dirs = Dirs { cache: at("cache"), recovery: at("secours"), own: at("a-moi"), models: at("modeles") };
    let studio = Studio::new(dirs, false, false, ear.clone());
    let path = studio.to_pics(None, Time::ZERO).unwrap();
    // Enregistrée avant le premier passage de Vids, qui ne regarde que chaque seconde.
    write_ocv(&path, &[200; 64 * 64 * 4], 64, 64).unwrap();
    studio.check_images();
    studio.check_images();
    assert!(ear.0.lock().unwrap().contains(&"media:touched"));
}
