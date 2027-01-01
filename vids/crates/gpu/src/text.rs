//! Le texte, dessiné par le processeur dans une petite image que la carte graphique pose ensuite.

use std::sync::{Mutex, OnceLock};

use cosmic_text::fontdb::Source;
use cosmic_text::{
    Attrs, Buffer, Command, Family, FontSystem, Metrics, Shaping, Style, SwashCache, SwashContent, Weight,
};
use openvids_core::{Align, Title};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, PremultipliedColorU8, Rect, Stroke, Transform};

/// La police d'Open, livrée avec Vids : un titre a la même allure sur tous les ordinateurs.
const ONEST: [&[u8]; 5] = [
    include_bytes!("../fonts/Onest-Regular.ttf"),
    include_bytes!("../fonts/Onest-Medium.ttf"),
    include_bytes!("../fonts/Onest-SemiBold.ttf"),
    include_bytes!("../fonts/Onest-Bold.ttf"),
    include_bytes!("../fonts/Onest-Black.ttf"),
];
pub const DEFAULT_FONT: &str = "Onest";

fn engine() -> &'static Mutex<(FontSystem, SwashCache)> {
    static ENGINE: OnceLock<Mutex<(FontSystem, SwashCache)>> = OnceLock::new();
    ENGINE.get_or_init(|| {
        let mut fs = FontSystem::new();
        for f in ONEST {
            fs.db_mut().load_font_source(Source::Binary(std::sync::Arc::new(f)));
        }
        Mutex::new((fs, SwashCache::new()))
    })
}

fn lock() -> std::sync::MutexGuard<'static, (FontSystem, SwashCache)> {
    // Une police tordue a pu interrompre un dessin : le moteur reste utilisable.
    engine().lock().unwrap_or_else(|e| e.into_inner())
}

/// Familles installées, celle d'Open en tête.
pub fn families() -> Vec<String> {
    let guard = lock();
    let mut names: Vec<String> =
        guard.0.db().faces().filter_map(|f| f.families.first().map(|(n, _)| n.clone())).collect();
    drop(guard);
    names.retain(|n| n != DEFAULT_FONT);
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names.insert(0, DEFAULT_FONT.into());
    names
}

/// `#rgb`, `#rrggbb` ou `#rrggbbaa`. Vide ou illisible : rien.
pub fn color(s: &str) -> Option<[f32; 4]> {
    let h = s.strip_prefix('#')?;
    if !h.is_ascii() {
        return None;
    }
    let long: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.into() };
    let v = |i: usize| long.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok()).map(|x| f32::from(x) / 255.0);
    match long.len() {
        6 => Some([v(0)?, v(2)?, v(4)?, 1.0]),
        8 => Some([v(0)?, v(2)?, v(4)?, v(6)?]),
        _ => None,
    }
}

/// Image d'un texte et place de son coin haut gauche dans le bloc.
pub struct TextImage {
    pub width: u32,
    pub height: u32,
    /// Prémultiplié.
    pub rgba: Vec<u8>,
    pub left: f32,
    pub top: f32,
    /// Taille du bloc : la largeur demandée et la hauteur des lignes, sans les marges.
    pub block: (f32, f32),
}

/// Combien de texte montrer, pour les arrivées lettre à lettre ou mot à mot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shown {
    All,
    Letters(usize),
    Words(usize),
}

pub fn count(text: &str, words: bool) -> usize {
    if words { text.split_whitespace().count() } else { text.chars().filter(|c| !c.is_whitespace()).count() }
}

/// Fin de la partie visible, en octets.
fn cut(text: &str, shown: Shown) -> usize {
    match shown {
        Shown::All => text.len(),
        Shown::Letters(n) => {
            text.char_indices().filter(|(_, c)| !c.is_whitespace()).nth(n).map_or(text.len(), |(i, _)| i)
        }
        Shown::Words(n) => {
            let mut inside = false;
            let mut seen = 0;
            for (i, c) in text.char_indices() {
                if !c.is_whitespace() && !inside {
                    if seen == n {
                        return i;
                    }
                    seen += 1;
                }
                inside = !c.is_whitespace();
            }
            text.len()
        }
    }
}

/// La famille et la graisse qui existent vraiment. Sans cela, une graisse absente (800 entre 700 et 900) ou une police
/// désinstallée ferait changer le titre de famille.
fn face(fs: &FontSystem, t: &Title) -> (String, Weight) {
    let nearest = |name: &str| {
        let want = i32::from(t.weight);
        fs.db()
            .faces()
            .filter(|f| f.families.iter().any(|(n, _)| n == name))
            .min_by_key(|f| (i32::from(f.weight.0) - want).abs() * 2 - i32::from(f.weight.0 as i32 > want))
            .map(|f| (name.to_owned(), f.weight))
    };
    nearest(&t.font).or_else(|| nearest(DEFAULT_FONT)).unwrap_or((DEFAULT_FONT.into(), Weight::NORMAL))
}

const SIDE_MAX: f32 = 8192.0;

/// Dessine `t` pour un cadre de `width × height`.
pub fn draw(t: &Title, width: f32, height: f32, shown: Shown) -> Option<TextImage> {
    if t.text.trim().is_empty() {
        return None;
    }
    let size = (t.size as f32 / 100.0 * height).clamp(2.0, 2000.0);
    let wide = (t.width as f32 / 100.0 * width).clamp(size.min(width), 8000.0);
    let mut guard = lock();
    let (fs, cache) = &mut *guard;
    let mut buffer = Buffer::new(fs, Metrics::new(size, size * (t.line_height as f32).clamp(0.5, 4.0)));
    buffer.set_size(fs, Some(wide), None);
    let (family, weight) = face(fs, t);
    let attrs = Attrs::new()
        .family(Family::Name(&family))
        .weight(weight)
        .style(if t.italic { Style::Italic } else { Style::Normal })
        .letter_spacing(t.tracking as f32 / 1000.0);
    buffer.set_text(fs, &t.text, &attrs, Shaping::Advanced);
    for line in &mut buffer.lines {
        line.set_align(Some(match t.align {
            Align::Left => cosmic_text::Align::Left,
            Align::Center => cosmic_text::Align::Center,
            Align::Right => cosmic_text::Align::Right,
        }));
    }
    buffer.shape_until_scroll(fs, false);

    let limit = cut(&t.text, shown);
    // Début de chaque paragraphe dans le texte entier.
    let starts: Vec<usize> = std::iter::once(0).chain(t.text.match_indices('\n').map(|(i, _)| i + 1)).collect();

    let mut path = PathBuilder::new();
    let mut pictures: Vec<(f32, f32, u32, u32, Vec<u8>)> = vec![];
    let (mut x0, mut x1, mut bottom) = (f32::MAX, f32::MIN, 0f32);
    for run in buffer.layout_runs() {
        bottom = bottom.max(run.line_top + run.line_height);
        let first = starts.get(run.line_i).copied().unwrap_or(0);
        for g in run.glyphs {
            x0 = x0.min(g.x);
            x1 = x1.max(g.x + g.w);
            if first + g.start >= limit {
                continue;
            }
            let at = g.physical((0.0, run.line_y), 1.0);
            let (ox, oy) = (at.x as f32, at.y as f32);
            match cache.get_outline_commands(fs, at.cache_key) {
                Some(commands) if !commands.is_empty() => outline(&mut path, commands, ox, oy),
                _ => {
                    // Émojis et polices en image.
                    let Some(img) = cache.get_image(fs, at.cache_key).as_ref() else { continue };
                    if img.content == SwashContent::Color && img.placement.width > 0 {
                        let p = img.placement;
                        pictures.push((ox + p.left as f32, oy - p.top as f32, p.width, p.height, img.data.clone()));
                    }
                }
            }
        }
    }
    drop(guard);
    if x0 > x1 {
        return None;
    }

    let line = if color(&t.outline).is_some() { (t.outline_width as f32 / 100.0 * size).max(0.0) } else { 0.0 };
    let shadow = (t.shadow as f32 / 100.0).clamp(0.0, 1.0);
    let back = color(&t.back);
    let pad = if back.is_some() { t.back_padding as f32 / 100.0 * size } else { 0.0 };
    // Les accents et les jambages dépassent des lignes.
    let margin = (size * 0.35 + line + shadow * size * 0.5).max(pad) + 2.0;
    let (left, top) = ((x0 - margin).floor(), -margin.ceil());
    let w = (x1 + margin - left).ceil().clamp(1.0, SIDE_MAX);
    let h = (bottom + margin - top).ceil().clamp(1.0, SIDE_MAX * 2.0);
    let mut map = Pixmap::new(w as u32, h as u32)?;
    let place = Transform::from_translate(-left, -top);
    let paint = |c: [f32; 4]| {
        let mut p = Paint { anti_alias: true, ..Paint::default() };
        let [r, g, b, a] = c.map(|v| v.clamp(0.0, 1.0));
        p.set_color(Color::from_rgba(r, g, b, a).unwrap_or(Color::BLACK));
        p
    };
    if let Some(mut c) = back {
        c[3] *= (t.back_opacity as f32 / 100.0).clamp(0.0, 1.0);
        let r = Rect::from_ltrb(x0 - pad, -pad * 0.45, x1 + pad, bottom + pad * 0.45);
        if let Some(p) = r.and_then(|r| rounded(r, (t.back_radius as f32 / 100.0 * size).max(0.0))) {
            map.fill_path(&p, &paint(c), FillRule::Winding, place, None);
        }
    }
    let path = path.finish();
    let stroke = Stroke { width: line * 2.0, line_join: tiny_skia::LineJoin::Round, ..Stroke::default() };
    if let Some(p) = &path {
        if shadow > 0.0 {
            let mut under = Pixmap::new(w as u32, h as u32)?;
            let black = paint([0.0, 0.0, 0.0, 1.0]);
            let place = place.post_translate(0.0, size * 0.05);
            under.fill_path(p, &black, FillRule::Winding, place, None);
            if line > 0.0 {
                under.stroke_path(p, &black, &stroke, place, None);
            }
            blur_alpha(&mut under, (size * 0.09).max(1.0) as usize);
            let paint = tiny_skia::PixmapPaint { opacity: shadow, ..Default::default() };
            map.draw_pixmap(0, 0, under.as_ref(), &paint, Transform::identity(), None);
        }
        // Le contour passe derrière : il n'amincit pas les lettres.
        if let Some(c) = color(&t.outline).filter(|_| line > 0.0) {
            map.stroke_path(p, &paint(c), &stroke, place, None);
        }
        map.fill_path(p, &paint(color(&t.color).unwrap_or([1.0; 4])), FillRule::Winding, place, None);
    }
    for (x, y, pw, ph, data) in pictures {
        if let Some(mut m) = Pixmap::new(pw, ph) {
            for (d, s) in m.pixels_mut().iter_mut().zip(data.chunks_exact(4)) {
                if let &[r, g, b, a] = s {
                    *d = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
                }
            }
            let at = ((x - left).round() as i32, (y - top).round() as i32);
            map.draw_pixmap(at.0, at.1, m.as_ref(), &Default::default(), Transform::identity(), None);
        }
    }
    Some(TextImage { width: map.width(), height: map.height(), rgba: map.take(), left, top, block: (wide, bottom) })
}

fn outline(b: &mut PathBuilder, commands: &[Command], x: f32, y: f32) {
    // L'axe vertical des polices monte.
    for c in commands {
        match c {
            Command::MoveTo(p) => b.move_to(x + p.x, y - p.y),
            Command::LineTo(p) => b.line_to(x + p.x, y - p.y),
            Command::QuadTo(c, p) => b.quad_to(x + c.x, y - c.y, x + p.x, y - p.y),
            Command::CurveTo(c, d, p) => b.cubic_to(x + c.x, y - c.y, x + d.x, y - d.y, x + p.x, y - p.y),
            Command::Close => b.close(),
        }
    }
}

fn rounded(r: Rect, radius: f32) -> Option<tiny_skia::Path> {
    let k = radius.min(r.width() / 2.0).min(r.height() / 2.0);
    let c = k * 0.5523;
    let (l, t, rr, b) = (r.left(), r.top(), r.right(), r.bottom());
    let mut p = PathBuilder::new();
    p.move_to(l + k, t);
    p.line_to(rr - k, t);
    p.cubic_to(rr - k + c, t, rr, t + k - c, rr, t + k);
    p.line_to(rr, b - k);
    p.cubic_to(rr, b - k + c, rr - k + c, b, rr - k, b);
    p.line_to(l + k, b);
    p.cubic_to(l + k - c, b, l, b - k + c, l, b - k);
    p.line_to(l, t + k);
    p.cubic_to(l, t + k - c, l + k - c, t, l + k, t);
    p.close();
    p.finish()
}

/// Trois moyennes glissantes : presque un flou gaussien. L'image est noire, seule l'opacité compte.
fn blur_alpha(map: &mut Pixmap, r: usize) {
    let (w, h) = (map.width() as usize, map.height() as usize);
    let mut a: Vec<u32> = map.pixels().iter().map(|p| u32::from(p.alpha()) * 256).collect();
    let mut line = vec![0u32; w.max(h)];
    let mut pass = |a: &mut Vec<u32>, count: usize, len: usize, step: usize, jump: usize| {
        for i in 0..count {
            for (k, l) in line.iter_mut().take(len).enumerate() {
                *l = a.get(i * jump + k * step).copied().unwrap_or(0);
            }
            let get = |k: usize| line.get(k).copied().filter(|_| k < len).unwrap_or(0) as u64;
            let mut sum: u64 = (0..=r).map(get).sum();
            for k in 0..len {
                if let Some(v) = a.get_mut(i * jump + k * step) {
                    *v = (sum / (2 * r as u64 + 1)) as u32;
                }
                sum += get(k + r + 1);
                if k >= r {
                    sum -= get(k - r);
                }
            }
        }
    };
    for _ in 0..3 {
        pass(&mut a, h, w, 1, w);
        pass(&mut a, w, h, w, 1);
    }
    for (p, a) in map.pixels_mut().iter_mut().zip(a) {
        *p = PremultipliedColorU8::from_rgba(0, 0, 0, (a / 256).min(255) as u8).unwrap_or(*p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title(text: &str) -> Title {
        Title { text: text.into(), ..Title::default() }
    }
    fn ink(i: &TextImage) -> u64 {
        i.rgba.chunks_exact(4).map(|p| u64::from(p[3])).sum()
    }

    #[test]
    fn colours_are_read() {
        assert_eq!(color("#fff"), Some([1.0; 4]));
        assert_eq!(color("#ff000080").unwrap()[3], 128.0 / 255.0);
        assert!(color("").is_none() && color("rouge").is_none() && color("#éé").is_none());
    }

    #[test]
    fn a_missing_weight_or_font_stays_in_the_family() {
        let of = |font: &str, weight| {
            let t = Title { font: font.into(), weight, ..title("Vacances") };
            draw(&t, 1920.0, 1080.0, Shown::All).unwrap().rgba
        };
        assert!(of("", 800) == of("", 900) && of("", 850) == of("", 900) && of("", 640) == of("", 600));
        assert!(of("Police inconnue", 700) == of("", 700) && of("", 700) != of("", 900));
    }

    #[test]
    fn text_is_drawn_centred_in_its_block() {
        let i = draw(&title("Bonjour"), 1920.0, 1080.0, Shown::All).unwrap();
        assert!(ink(&i) > 100_000);
        let middle = i.left + i.width as f32 / 2.0;
        assert!((middle - i.block.0 / 2.0).abs() < 3.0, "{middle} {}", i.block.0);
        let l = draw(&Title { align: Align::Left, ..title("Bonjour") }, 1920.0, 1080.0, Shown::All).unwrap();
        assert!(l.left < 0.0 && l.left > -60.0);
        // Deux lignes sont deux fois plus hautes.
        let two = draw(&title("Bonjour\nà tous"), 1920.0, 1080.0, Shown::All).unwrap();
        assert!((two.block.1 / i.block.1 - 2.0).abs() < 0.01);
        assert!(draw(&title("  \n "), 1920.0, 1080.0, Shown::All).is_none());
    }

    #[test]
    fn options_add_ink_and_reveals_grow() {
        let plain = ink(&draw(&title("Un deux trois"), 1280.0, 720.0, Shown::All).unwrap());
        for t in [
            Title { outline: "#000".into(), ..title("Un deux trois") },
            Title { shadow: 80.0, ..title("Un deux trois") },
            Title { back: "#123456".into(), ..title("Un deux trois") },
            Title { weight: 900, ..title("Un deux trois") },
        ] {
            assert!(ink(&draw(&t, 1280.0, 720.0, Shown::All).unwrap()) > plain, "{t:?}");
        }
        assert_eq!((count("Un deux trois", true), count("Un deux trois", false)), (3, 11));
        let steps: Vec<u64> =
            (0..=3).map(|n| ink(&draw(&title("Un deux trois"), 1280.0, 720.0, Shown::Words(n)).unwrap())).collect();
        assert!(steps[0] == 0 && steps.windows(2).all(|w| w[0] < w[1]) && steps[3] == plain);
        assert_eq!(cut("à b\nc", Shown::Letters(2)), 5);
    }
}
