use super::*;
use crate::time::FrameRate;

const S: fn(i64) -> Time = Time::secs;

/// Deux vidéos de 10 et 20 s avec du son, une image, une musique d'une minute.
fn project() -> Project {
    let mut p = Project::default();
    let mut add = |name: &str, kind, secs, sound: bool| {
        let id = p.new_id();
        let video = (kind != MediaKind::Audio).then(|| VideoInfo {
            width: 1920,
            height: 1080,
            rate: FrameRate::new(25, 1),
            ..VideoInfo::default()
        });
        let audio = sound.then(|| AudioInfo { rate: 48000, channels: 2, ..AudioInfo::default() });
        p.media.push(Arc::new(Media {
            id,
            name: name.into(),
            kind,
            duration: S(secs),
            video,
            audio,
            ..Media::default()
        }));
        id
    };
    add("a", MediaKind::Video, 10, true);
    add("b", MediaKind::Video, 20, true);
    add("photo", MediaKind::Image, 0, false);
    add("musique", MediaKind::Audio, 60, true);
    p
}
fn media(p: &Project, name: &str) -> Content {
    Content::Media { media: p.media.iter().find(|m| m.name == name).unwrap().id }
}
fn src(p: &Project, name: &str) -> Source {
    Source {
        content: media(p, name),
        name: None,
        from: None,
        to: None,
        duration: None,
        no_video: false,
        no_audio: false,
    }
}
fn place(p: &mut Project, names: &[&str], at: i64, mode: Mode) -> Vec<Id> {
    let sources = names.iter().map(|n| src(p, n)).collect();
    apply(p, Op::Place { sources, at: S(at), mode, video: None, audio: None, ends: Ends::default() })
        .unwrap()
        .select
        .unwrap()
}
/// Clips d'une piste en secondes : début, fin, point d'entrée.
fn spans(p: &Project, video: bool, i: usize) -> Vec<(f64, f64, f64)> {
    let s = p.active().unwrap();
    let t = if video { &s.video[i] } else { &s.audio[i] };
    t.clips.iter().map(|c| (c.start.as_secs(), c.end().as_secs(), c.source_in.as_secs())).collect()
}
fn check(p: &Project) {
    for s in &p.sequences {
        let mut ids: Vec<Id> = s.clips().map(|c| c.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), s.clips().count(), "identifiants en double");
        for t in s.tracks() {
            for w in t.clips.windows(2) {
                assert!(w[0].end() <= w[1].start, "chevauchement");
            }
            for c in &t.clips {
                assert!(c.duration > Time::ZERO && c.start >= Time::ZERO);
                assert_eq!(s.rate.snap(c.start), c.start, "hors image");
                assert_eq!(s.rate.snap(c.end()), c.end(), "hors image");
                // Un clip d'une seule image, très accéléré, peut déborder d'une fraction d'image : on montre la dernière.
                let len = p.source_duration(&c.content).map(|l| l + Time::millis(1));
                assert!(
                    c.duration == s.rate.frame() || crate::lane::fits(c, len),
                    "sort de la source {:?} {:?} {:?} {:?} {:?} {:?}",
                    c.start,
                    c.duration,
                    c.source_in,
                    c.lead,
                    c.speed,
                    len
                );
                assert!(c.id < p.next_id);
            }
        }
    }
}
fn ids(p: &Project, video: bool, i: usize) -> Vec<Id> {
    let s = p.active().unwrap();
    if video { &s.video[i] } else { &s.audio[i] }.clips.iter().map(|c| c.id).collect()
}

#[test]
fn dropped_videos_line_up_and_give_the_format() {
    let mut p = project();
    place(&mut p, &["a", "b"], 0, Mode::Append);
    let s = p.active().unwrap();
    assert_eq!((s.width, s.height, s.rate, s.auto), (1920, 1080, FrameRate::new(25, 1), false));
    assert_eq!(spans(&p, true, 0), [(0.0, 10.0, 0.0), (10.0, 30.0, 0.0)]);
    assert_eq!(spans(&p, false, 0), spans(&p, true, 0));
    let links: Vec<_> = p.active().unwrap().clips().map(|c| c.link.unwrap()).collect();
    assert_eq!((links[0], links[1]), (links[2], links[3]));
    assert_ne!(links[0], links[1]);
    check(&p);
}

#[test]
fn portrait_phones_and_slow_motion_choose_a_sensible_format() {
    let mut p = project();
    let v = Arc::make_mut(&mut p.media[0]).video.as_mut().unwrap();
    (v.width, v.height, v.rate, v.variable) = (1080, 1920, FrameRate::new(23976, 100), true);
    place(&mut p, &["a"], 0, Mode::Append);
    let s = p.active().unwrap();
    assert_eq!((s.width, s.height), (1080, 1920));
    assert!(s.rate.as_f64() <= 61.0 && s.rate.as_f64() >= 29.0);
    check(&p);
}

#[test]
fn insert_pushes_and_overwrite_replaces() {
    let mut p = project();
    place(&mut p, &["b"], 0, Mode::Append);
    place(&mut p, &["a"], 5, Mode::Insert);
    assert_eq!(spans(&p, true, 0), [(0.0, 5.0, 0.0), (5.0, 15.0, 0.0), (15.0, 30.0, 5.0)]);
    assert_eq!(spans(&p, false, 0), spans(&p, true, 0));
    let s = p.active().unwrap();
    // Les deux moitiés ne sont plus liées entre elles, mais chacune l'est à son son.
    assert_eq!(s.video[0].clips[2].link, s.audio[0].clips[2].link);
    assert_ne!(s.video[0].clips[0].link, s.video[0].clips[2].link);
    place(&mut p, &["photo"], 12, Mode::Overwrite);
    assert_eq!(spans(&p, true, 0), [(0.0, 5.0, 0.0), (5.0, 12.0, 0.0), (12.0, 17.0, 0.0), (17.0, 30.0, 7.0)]);
    assert_eq!(spans(&p, false, 0).len(), 3);
    check(&p);
}

#[test]
fn three_and_four_point_edits() {
    let mut p = project();
    let one = |p: &mut Project, ends, from, to| {
        let sources = vec![Source { from: Some(S(from)), to: Some(S(to)), ..src(p, "b") }];
        apply(p, Op::Place { sources, at: S(10), mode: Mode::Overwrite, video: None, audio: None, ends }).unwrap();
        let v = p.active().unwrap().video[0].clips[0].clone();
        check(p);
        apply(p, Op::Delete { ids: vec![ids(p, true, 0)[0], ids(p, false, 0)[0]], ripple: false }).unwrap();
        (v.start.as_secs(), v.end().as_secs(), v.source_in.as_secs(), v.speed.num as f64 / v.speed.den as f64)
    };
    assert_eq!(one(&mut p, Ends { until: Some(S(14)), ..Ends::default() }, 2, 12), (10.0, 14.0, 2.0, 1.0));
    assert_eq!(one(&mut p, Ends { until: Some(S(14)), back: true, fit: false }, 2, 12), (10.0, 14.0, 8.0, 1.0));
    assert_eq!(one(&mut p, Ends { until: Some(S(15)), back: false, fit: true }, 2, 12), (10.0, 15.0, 2.0, 2.0));
}

#[test]
fn music_goes_on_its_own_track_and_never_moves_with_the_cuts() {
    let mut p = project();
    place(&mut p, &["a", "b"], 0, Mode::Append);
    place(&mut p, &["musique"], 0, Mode::Music);
    let s = p.active().unwrap();
    let i = s.audio.iter().position(|t| t.role == Role::Music).unwrap();
    assert_eq!(spans(&p, false, i), [(0.0, 60.0, 0.0)]);
    assert_eq!(p.active().unwrap().duration(), S(30));
    let first = [ids(&p, true, 0)[0], ids(&p, false, 0)[0]];
    apply(&mut p, Op::Delete { ids: first.to_vec(), ripple: true }).unwrap();
    assert_eq!(spans(&p, false, i), [(0.0, 60.0, 0.0)]);
    assert_eq!(p.active().unwrap().duration(), S(20));
    apply(&mut p, Op::Range { a: S(2), b: S(3), ripple: true }).unwrap();
    assert_eq!(spans(&p, false, i).len(), 1);
    check(&p);
}

#[test]
fn titles_go_above_and_follow_their_shot() {
    let mut p = project();
    place(&mut p, &["a", "b"], 0, Mode::Append);
    let title = Content::Title { title: Arc::new(Title { text: "Bonjour\nvous".into(), ..Title::default() }) };
    let source = Source {
        content: title,
        name: None,
        from: None,
        to: None,
        duration: Some(S(3)),
        no_video: false,
        no_audio: false,
    };
    let op = Op::Place {
        sources: vec![source],
        at: S(12),
        mode: Mode::Above,
        video: None,
        audio: None,
        ends: Ends::default(),
    };
    apply(&mut p, op.clone()).unwrap();
    assert_eq!(spans(&p, true, 1), [(12.0, 15.0, 0.0)]);
    assert_eq!(p.active().unwrap().video[1].clips[0].name, "Bonjour");
    apply(&mut p, op).unwrap();
    assert_eq!(spans(&p, true, 2), [(12.0, 15.0, 0.0)]);
    // « b » passe devant « a » : ses titres suivent, son son aussi.
    let order = ids(&p, true, 0);
    apply(&mut p, Op::Reorder { id: order[1], before: Some(order[0]) }).unwrap();
    assert_eq!(ids(&p, true, 0), [order[1], order[0]]);
    assert_eq!(spans(&p, true, 0), [(0.0, 20.0, 0.0), (20.0, 30.0, 0.0)]);
    assert_eq!(spans(&p, true, 1), [(2.0, 5.0, 0.0)]);
    assert_eq!(spans(&p, false, 0), spans(&p, true, 0));
    // Puis à la fin.
    apply(&mut p, Op::Reorder { id: order[1], before: None }).unwrap();
    assert_eq!(ids(&p, true, 0), order);
    assert_eq!(spans(&p, true, 1), [(12.0, 15.0, 0.0)]);
    assert_eq!(apply(&mut p, Op::Reorder { id: order[1], before: None }), Err(EditError::Nothing));
    check(&p);
}

#[test]
fn trims_stop_at_neighbours_and_at_the_source() {
    let mut p = project();
    place(&mut p, &["a", "b"], 0, Mode::Append);
    let (v, a) = (ids(&p, true, 0), ids(&p, false, 0));
    let trim = |p: &mut Project, i: usize, edge, dt, mode| {
        apply(p, Op::Trim { ids: vec![v[i], a[i]], edge, dt, mode }).unwrap();
        assert_eq!(spans(p, true, 0), spans(p, false, 0));
        check(p);
        spans(p, true, 0)
    };
    // Collé au suivant et au bout de sa source : rien ne bouge.
    assert_eq!(trim(&mut p, 0, Edge::End, S(3), TrimMode::Normal)[0], (0.0, 10.0, 0.0));
    assert_eq!(trim(&mut p, 0, Edge::End, S(-4), TrimMode::Normal), [(0.0, 6.0, 0.0), (10.0, 30.0, 0.0)]);
    assert_eq!(trim(&mut p, 0, Edge::End, S(1), TrimMode::Normal)[0], (0.0, 7.0, 0.0));
    assert_eq!(trim(&mut p, 1, Edge::Start, S(5), TrimMode::Ripple), [(0.0, 7.0, 0.0), (10.0, 25.0, 5.0)]);
    assert_eq!(trim(&mut p, 0, Edge::End, S(-2), TrimMode::Ripple), [(0.0, 5.0, 0.0), (8.0, 23.0, 5.0)]);
    let gap = p.active().unwrap().video[0].id;
    apply(&mut p, Op::CloseGap { track: gap, t: S(6) }).unwrap();
    assert_eq!(spans(&p, true, 0), [(0.0, 5.0, 0.0), (5.0, 20.0, 5.0)]);
    // Compensation : la coupe avance, au plus jusqu'au début de la source du second.
    assert_eq!(trim(&mut p, 1, Edge::Start, S(-2), TrimMode::Roll), [(0.0, 3.0, 0.0), (3.0, 20.0, 3.0)]);
    assert_eq!(trim(&mut p, 0, Edge::End, S(30), TrimMode::Roll), [(0.0, 10.0, 0.0), (10.0, 20.0, 10.0)]);
    // Il reste toujours au moins une image.
    let one = trim(&mut p, 1, Edge::End, S(-99), TrimMode::Ripple);
    assert!((one[1].1 - 10.04).abs() < 1e-9);
}

#[test]
fn slip_and_slide_keep_the_length() {
    let mut p = project();
    place(&mut p, &["b", "a", "b"], 0, Mode::Append);
    apply(&mut p, Op::Range { a: S(15), b: S(23), ripple: true }).unwrap();
    // b [0,15] · a [15,22] à partir de 3 · b [22,42]
    let mid = [ids(&p, true, 0)[1], ids(&p, false, 0)[1]];
    apply(&mut p, Op::Slip { ids: mid.to_vec(), dt: S(-1) }).unwrap();
    assert_eq!(spans(&p, true, 0)[1], (15.0, 22.0, 2.0));
    apply(&mut p, Op::Slip { ids: mid.to_vec(), dt: S(50) }).unwrap();
    assert_eq!(spans(&p, true, 0)[1], (15.0, 22.0, 3.0));
    apply(&mut p, Op::Slide { ids: mid.to_vec(), dt: S(2) }).unwrap();
    assert_eq!(spans(&p, true, 0), [(0.0, 17.0, 0.0), (17.0, 24.0, 3.0), (24.0, 42.0, 2.0)]);
    apply(&mut p, Op::Slide { ids: mid.to_vec(), dt: S(-99) }).unwrap();
    assert_eq!(spans(&p, true, 0)[2].2, 0.0);
    assert_eq!(spans(&p, true, 0), spans(&p, false, 0));
    check(&p);
}

#[test]
fn splitting_keeps_pairs_and_deleting_ripples_everywhere() {
    let mut p = project();
    place(&mut p, &["b"], 0, Mode::Append);
    let right = apply(&mut p, Op::Split { t: S(8), ids: None }).unwrap().select.unwrap();
    apply(&mut p, Op::Split { t: S(12), ids: None }).unwrap();
    assert_eq!(spans(&p, true, 0), [(0.0, 8.0, 0.0), (8.0, 12.0, 8.0), (12.0, 20.0, 12.0)]);
    let s = p.active().unwrap();
    assert_eq!(s.video[0].clips[1].link, s.audio[0].clips[1].link);
    assert_eq!(right, [s.video[0].clips[1].id, s.audio[0].clips[1].id]);
    apply(&mut p, Op::AddMarker { t: S(15), name: String::new(), color: String::new() }).unwrap();
    apply(&mut p, Op::Delete { ids: right.clone(), ripple: true }).unwrap();
    assert_eq!(spans(&p, true, 0), [(0.0, 8.0, 0.0), (8.0, 16.0, 12.0)]);
    assert_eq!(spans(&p, false, 0), spans(&p, true, 0));
    assert_eq!(p.active().unwrap().markers[0].t, S(11));
    assert_eq!(apply(&mut p, Op::Split { t: S(8), ids: None }), Err(EditError::Nothing));
    check(&p);
}

#[test]
fn moving_overwrites_inserts_and_copies() {
    let mut p = project();
    place(&mut p, &["a", "b"], 0, Mode::Append);
    let (v, a) = (ids(&p, true, 0), ids(&p, false, 0));
    apply(&mut p, Op::Move { ids: vec![v[0], a[0]], dt: S(15), dv: 1, da: 0, insert: false, copy: false }).unwrap();
    assert_eq!(spans(&p, true, 1), [(15.0, 25.0, 0.0)]);
    assert_eq!(spans(&p, false, 0), [(10.0, 15.0, 0.0), (15.0, 25.0, 0.0), (25.0, 30.0, 15.0)]);
    apply(&mut p, Op::Move { ids: vec![v[0]], dt: S(-99), dv: 9, da: 0, insert: false, copy: true }).unwrap();
    assert!(p.active().unwrap().video.len() > 9);
    assert_eq!(spans(&p, true, 10), [(0.0, 10.0, 0.0)]);
    let mut q = project();
    place(&mut q, &["a", "b"], 0, Mode::Append);
    let (v, a) = (ids(&q, true, 0), ids(&q, false, 0));
    apply(&mut q, Op::Move { ids: vec![v[0], a[0]], dt: S(30), dv: 0, da: 0, insert: true, copy: false }).unwrap();
    assert_eq!(ids(&q, true, 0), [v[1], v[0]]);
    assert_eq!(spans(&q, true, 0), [(0.0, 20.0, 0.0), (20.0, 30.0, 0.0)]);
    check(&p);
    check(&q);
}

#[test]
fn speed_reverse_stretch_and_freeze() {
    let mut p = project();
    place(&mut p, &["a", "b"], 0, Mode::Append);
    let pair = vec![ids(&p, true, 0)[0], ids(&p, false, 0)[0]];
    apply(&mut p, Op::Speed { ids: pair.clone(), num: 2, den: 1, reversed: true, ripple: true }).unwrap();
    assert_eq!(spans(&p, true, 0), [(0.0, 5.0, 0.0), (5.0, 25.0, 0.0)]);
    assert_eq!(spans(&p, false, 0), spans(&p, true, 0));
    apply(&mut p, Op::Speed { ids: pair.clone(), num: 1, den: 2, reversed: false, ripple: true }).unwrap();
    assert_eq!(spans(&p, true, 0)[1].0, 20.0);
    assert_eq!(spans(&p, false, 0), spans(&p, true, 0));
    apply(&mut p, Op::Stretch { ids: pair.clone(), edge: Edge::End, dt: S(-15) }).unwrap();
    let c = p.active().unwrap().clip(pair[0]).unwrap().clone();
    assert_eq!((c.duration, c.source_len(), c.speed.num, c.speed.den), (S(5), S(10), 2, 1));
    check(&p);
    let mut q = project();
    place(&mut q, &["a", "b"], 0, Mode::Append);
    let id = ids(&q, true, 0)[0];
    apply(&mut q, Op::Freeze { id, t: S(4), duration: S(2) }).unwrap();
    assert_eq!(spans(&q, true, 0), [(0.0, 4.0, 0.0), (4.0, 6.0, 4.0), (6.0, 12.0, 4.0), (12.0, 32.0, 0.0)]);
    let still = &q.active().unwrap().video[0].clips[1];
    assert_eq!(still.source_at(S(5)), S(4));
    check(&q);
}

#[test]
fn a_ramp_keeps_the_content_and_ripples() {
    let mut p = project();
    place(&mut p, &["a", "b"], 0, Mode::Append);
    let pair = vec![ids(&p, true, 0)[0], ids(&p, false, 0)[0]];
    let k = |t, v| Key { t: S(t), v, ease: Ease::Linear };
    apply(&mut p, Op::Ramp { ids: pair, keys: vec![k(0, 1.0), k(2, 0.25), k(4, 0.25), k(6, 2.0)] }).unwrap();
    let c = p.active().unwrap().video[0].clips[0].clone();
    assert!((c.source_len().as_secs() - 10.0).abs() < 0.1, "{}", c.source_len().as_secs());
    assert_eq!(spans(&p, true, 0)[1].0, c.end().as_secs());
    assert_eq!(spans(&p, false, 0), spans(&p, true, 0));
    check(&p);
}

#[test]
fn locked_tracks_are_left_alone() {
    let mut p = project();
    place(&mut p, &["a", "b"], 0, Mode::Append);
    let audio = p.active().unwrap().audio[0].id;
    let lock = TrackPatch { locked: Some(true), ..TrackPatch::default() };
    apply(&mut p, Op::PatchTrack { id: audio, patch: lock }).unwrap();
    let before = spans(&p, false, 0);
    apply(&mut p, Op::Split { t: S(4), ids: None }).unwrap();
    apply(&mut p, Op::Range { a: S(1), b: S(2), ripple: true }).unwrap();
    assert_eq!(spans(&p, false, 0), before);
    let a = ids(&p, false, 0);
    assert_eq!(apply(&mut p, Op::Delete { ids: a, ripple: false }), Err(EditError::Locked));
    check(&p);
}

#[test]
fn values_and_keyframes_follow_the_clip() {
    let mut p = project();
    place(&mut p, &["a"], 0, Mode::Append);
    let id = ids(&p, true, 0)[0];
    let target = Target::Clip { id };
    apply(&mut p, Op::Animate { target, path: "look.scale".into(), t: S(2), on: true }).unwrap();
    apply(&mut p, Op::Set { target, path: "look.scale".into(), t: S(6), v: 200.0 }).unwrap();
    let value = |p: &Project, t| {
        let c = p.active().unwrap().video[0].at(S(t)).unwrap().clone();
        c.look.scale.at(c.local(S(t)))
    };
    assert_eq!((value(&p, 1), value(&p, 4), value(&p, 7)), (100.0, 150.0, 200.0));
    // Rogner et couper ne déplacent pas l'animation.
    apply(&mut p, Op::Trim { ids: vec![id], edge: Edge::Start, dt: S(1), mode: TrimMode::Normal }).unwrap();
    apply(&mut p, Op::Split { t: S(4), ids: None }).unwrap();
    assert_eq!((value(&p, 3) > 100.0, value(&p, 4), value(&p, 7)), (true, 150.0, 200.0));
    assert_eq!(apply(&mut p, Op::Set { target, path: "look.rien".into(), t: S(0), v: 1.0 }), Err(EditError::BadValue));
    assert_eq!(
        apply(&mut p, Op::Set { target, path: "look.x".into(), t: S(0), v: f64::NAN }),
        Err(EditError::BadValue)
    );
}

#[test]
fn effects_go_where_they_belong() {
    let mut p = project();
    place(&mut p, &["a"], 0, Mode::Append);
    let (v, a) = (ids(&p, true, 0)[0], ids(&p, false, 0)[0]);
    let both = vec![Target::Clip { id: v }, Target::Clip { id: a }];
    let add = |kind: &str| Op::AddEffect {
        targets: both.clone(),
        kind: kind.into(),
        values: BTreeMap::new(),
        data: BTreeMap::new(),
    };
    for k in ["blur", "lut", "grade", "eq"] {
        apply(&mut p, add(k)).unwrap();
    }
    let s = p.active().unwrap();
    let kinds = |id| s.clip(id).unwrap().effects.iter().map(|e| e.kind.clone()).collect::<Vec<_>>();
    assert_eq!((kinds(v), kinds(a)), (vec!["grade".into(), "lut".into(), "blur".into()], vec!["eq".to_string()]));
    assert_eq!(apply(&mut p, add("rien")), Err(EditError::BadValue));
    let from = Box::new(Clip::clone(p.active().unwrap().clip(v).unwrap()));
    place(&mut p, &["b"], 0, Mode::Append);
    let other = ids(&p, true, 0)[1];
    apply(&mut p, Op::PasteLook { ids: vec![other], from, parts: vec![Part::Color] }).unwrap();
    assert_eq!(p.active().unwrap().clip(other).unwrap().effects.len(), 2);
    check(&p);
}

#[test]
fn a_cut_has_one_transition() {
    let mut p = project();
    place(&mut p, &["a", "b"], 0, Mode::Append);
    let v = ids(&p, true, 0);
    let tr = Some(Transition { kind: "circle".into(), duration: S(1) });
    apply(&mut p, Op::SetTransition { ids: vec![v[0]], edge: Edge::End, transition: tr.clone() }).unwrap();
    let s = p.active().unwrap();
    assert!(s.clip(v[0]).unwrap().transition_out.is_none());
    assert_eq!(s.clip(v[1]).unwrap().transition_in, tr);
    apply(&mut p, Op::TransitionsEverywhere { transition: Some(Transition::default()) }).unwrap();
    assert_eq!(p.active().unwrap().audio[0].clips[1].transition_in.as_ref().unwrap().kind, "constant");
    apply(&mut p, Op::TransitionsEverywhere { transition: None }).unwrap();
    assert!(p.active().unwrap().clips().all(|c| c.transition_in.is_none()));
}

#[test]
fn nesting_never_loops() {
    let mut p = project();
    place(&mut p, &["a", "b"], 0, Mode::Append);
    let outer = p.active;
    let first = vec![ids(&p, true, 0)[0], ids(&p, false, 0)[0]];
    apply(&mut p, Op::Nest { ids: first, name: "Intro".into() }).unwrap();
    assert_eq!(spans(&p, true, 0), [(0.0, 10.0, 0.0), (10.0, 30.0, 0.0)]);
    assert_eq!(spans(&p, false, 0), spans(&p, true, 0));
    let inner = p.sequences[1].id;
    assert!(p.nests(outer, inner) && !p.nests(inner, outer));
    check(&p);
    apply(&mut p, Op::OpenSequence { id: inner }).unwrap();
    let source = Source { content: Content::Sequence { sequence: outer }, ..src(&p, "a") };
    let op = Op::Place {
        sources: vec![source],
        at: S(0),
        mode: Mode::Append,
        video: None,
        audio: None,
        ends: Ends::default(),
    };
    assert_eq!(apply(&mut p, op), Err(EditError::Loop));
}

#[test]
fn multicam_cuts_between_angles() {
    let mut p = project();
    let (a, b) = (p.media[0].id, p.media[1].id);
    apply(&mut p, Op::AddMulticam { name: "Concert".into(), angles: vec![(a, S(3)), (b, S(0))] }).unwrap();
    let cam = p.sequences[1].id;
    assert_eq!(p.sequences[1].video[0].clips[0].start, S(3));
    let source = Source { content: Content::Angle { sequence: cam, angle: 0 }, ..src(&p, "a") };
    apply(
        &mut p,
        Op::Place {
            sources: vec![source],
            at: S(0),
            mode: Mode::Append,
            video: None,
            audio: None,
            ends: Ends::default(),
        },
    )
    .unwrap();
    apply(&mut p, Op::CutAngle { t: S(5), angle: 1 }).unwrap();
    let clips = &p.active().unwrap().video[0].clips;
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[1].content, Content::Angle { sequence: cam, angle: 1 });
    // Le son reste d'un seul tenant.
    assert_eq!(p.active().unwrap().audio[0].clips.len(), 1);
    assert_eq!(apply(&mut p, Op::CutAngle { t: S(6), angle: 1 }), Err(EditError::Nothing));
}

#[test]
fn captions_never_overlap() {
    let mut p = project();
    for (a, b) in [(5, 9), (1, 6), (3, 4)] {
        apply(&mut p, Op::AddCaption { start: S(a), end: S(b), text: format!("à {a}") }).unwrap();
    }
    let list = |p: &Project| {
        p.active().unwrap().captions.items.iter().map(|c| (c.start.as_secs(), c.end.as_secs())).collect::<Vec<_>>()
    };
    assert_eq!(list(&p), [(1.0, 3.0), (3.0, 4.0), (5.0, 9.0)]);
    let id = p.active().unwrap().captions.items[2].id;
    apply(&mut p, Op::SplitCaption { id, t: S(7), at: 1 }).unwrap();
    assert_eq!(list(&p).len(), 4);
    apply(&mut p, Op::MergeCaption { id }).unwrap();
    assert_eq!(p.active().unwrap().captions.items[2].text, "à\n5");
}

#[test]
fn changing_the_rate_keeps_everything_on_frames() {
    let mut p = project();
    place(&mut p, &["a", "b", "a"], 0, Mode::Append);
    apply(&mut p, Op::Split { t: Time::millis(3280), ids: None }).unwrap();
    let id = p.active;
    let patch = SequencePatch { rate: Some(FrameRate::new(24000, 1001)), ..SequencePatch::default() };
    apply(&mut p, Op::PatchSequence { id, patch }).unwrap();
    let s = p.active().unwrap();
    for w in s.video[0].clips.windows(2) {
        assert_eq!(w[0].end(), w[1].start);
    }
}

mod random {
    //! Des milliers de montages au hasard : quoi qu'on fasse, le projet reste cohérent.
    use super::*;
    use proptest::prelude::*;

    fn op() -> impl Strategy<Value = (u8, u8, u8, i32, bool)> {
        (0u8..15, any::<u8>(), any::<u8>(), -400i32..400, any::<bool>())
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 300, ..ProptestConfig::default() })]
        #[test]
        fn any_sequence_of_edits_stays_sound(ops in prop::collection::vec(op(), 1..40)) {
            let mut p = project();
            place(&mut p, &["a", "b", "photo"], 0, Mode::Append);
            for (kind, x, y, n, flag) in ops {
                let s = p.active().unwrap().clone();
                let all: Vec<Id> = s.clips().map(|c| c.id).collect();
                let pick = |k: u8| all.get(k as usize % all.len().max(1)).copied().unwrap_or(0);
                let mut some = vec![pick(x)];
                if flag {
                    some.push(pick(y));
                }
                let dt = Time::millis(i64::from(n) * 37);
                let t = Time::millis(i64::from(n.abs()) * 91);
                let edge = if flag { Edge::Start } else { Edge::End };
                let names = ["a", "b", "photo", "musique"];
                let source = src(&p, names[x as usize % 4]);
                let modes = [Mode::Insert, Mode::Overwrite, Mode::Append, Mode::Above, Mode::Music];
                let trims = [TrimMode::Normal, TrimMode::Ripple, TrimMode::Roll];
                let op = match kind {
                    0 | 1 => Op::Place { sources: vec![source], at: t, mode: modes[y as usize % 5], video: None, audio: None, ends: Ends::default() },
                    2 => Op::Move { ids: some, dt, dv: i32::from(y % 5) - 2, da: i32::from(x % 3) - 1, insert: x % 2 == 0, copy: y % 3 == 0 },
                    3 | 4 => Op::Trim { ids: some, edge, dt, mode: trims[y as usize % 3] },
                    5 => Op::Slip { ids: some, dt },
                    6 => Op::Slide { ids: vec![pick(x)], dt },
                    7 => Op::Stretch { ids: some, edge, dt },
                    8 | 9 => Op::Split { t, ids: flag.then_some(some) },
                    10 => Op::Delete { ids: some, ripple: flag },
                    11 => Op::Range { a: t, b: t + Time::secs(2), ripple: flag },
                    12 => Op::Speed { ids: some, num: i64::from(x % 7) + 1, den: i64::from(y % 5) + 1, reversed: flag, ripple: y % 2 == 0 },
                    13 => Op::Freeze { id: pick(x), t, duration: Time::secs(1) },
                    _ => Op::Reorder { id: pick(x), before: flag.then_some(pick(y)) },
                };
                let before = p.clone();
                if apply(&mut p, op.clone()).is_err() {
                    prop_assert_eq!(&p, &before, "une erreur a laissé des traces");
                }
                check(&p);
            }
            let json = serde_json::to_string(&p).unwrap();
            prop_assert_eq!(serde_json::from_str::<Project>(&json).unwrap(), p);
        }
    }
}
