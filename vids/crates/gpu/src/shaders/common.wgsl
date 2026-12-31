// Socle commun : une passe lit jusqu'à trois images et un cube, et remplit sa cible d'un seul triangle.
// Les couleurs sont dans le signal Rec.709, prémultipliées par leur opacité.

struct Params { v: array<vec4f, 64> };
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var lin: sampler;
@group(0) @binding(2) var t0: texture_2d<f32>;
@group(0) @binding(3) var t1: texture_2d<f32>;
@group(0) @binding(4) var t2: texture_2d<f32>;
@group(0) @binding(5) var cube: texture_3d<f32>;

struct V { @builtin(position) pos: vec4f, @location(0) uv: vec2f };

@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
  let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
  return V(vec4f(uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0), uv);
}

const LUMA = vec3f(0.2126, 0.7152, 0.0722);
fn luma(c: vec3f) -> f32 { return dot(c, LUMA); }
fn to_linear(c: vec3f) -> vec3f { return pow(max(c, vec3f(0.0)), vec3f(2.4)); }
fn to_signal(c: vec3f) -> vec3f { return pow(max(c, vec3f(0.0)), vec3f(1.0 / 2.4)); }
fn straight(c: vec4f) -> vec4f { return vec4f(c.rgb / max(c.a, 1e-5), c.a); }
fn premul(c: vec4f) -> vec4f { return vec4f(c.rgb * c.a, c.a); }
fn size0() -> vec2f { return vec2f(textureDimensions(t0)); }

@fragment fn fs_copy(i: V) -> @location(0) vec4f { return textureSampleLevel(t0, lin, i.uv, 0.0); }
@fragment fn fs_fill(i: V) -> @location(0) vec4f { return p.v[0]; }

// ─── Entrée : du format de la vidéo au signal Rec.709 ───────────────────────

// v0 : pas des prises (en part d'image), prises par axe, quarts de tour, espace de couleur.
// v1 : place de la couleur dans les plans : pente et décalage horizontaux, pente verticale.
// v2 : poids des deux octets de la lumière, puis de la couleur.
// v3 : plans entrelacés. v4 à v6 : matrice, décalage en dernière colonne.
fn turn(uv: vec2f, turns: i32) -> vec2f {
  switch turns {
    case 1: { return vec2f(uv.y, 1.0 - uv.x); }
    case 2: { return vec2f(1.0) - uv; }
    case 3: { return vec2f(1.0 - uv.y, uv.x); }
    default: { return uv; }
  }
}

@fragment fn fs_yuv(i: V) -> @location(0) vec4f {
  let n = max(i32(p.v[0].z), 1);
  var sum = vec3f(0.0);
  for (var y = 0; y < n; y++) {
    for (var x = 0; x < n; x++) {
      let off = ((vec2f(f32(x), f32(y)) + 0.5) / f32(n) - 0.5) * p.v[0].xy;
      let uv = turn(i.uv + off, i32(p.v[0].w));
      let c = vec2f(uv.x * p.v[1].x + p.v[1].y, uv.y * p.v[1].z);
      let l = dot(textureSampleLevel(t0, lin, uv, 0.0).rg, p.v[2].xy);
      let a = textureSampleLevel(t1, lin, c, 0.0);
      if (p.v[3].x < 0.5) {
        sum += vec3f(l, dot(a.rg, p.v[2].zw), dot(textureSampleLevel(t2, lin, c, 0.0).rg, p.v[2].zw));
      } else if (p.v[3].y < 0.5) {
        sum += vec3f(l, a.r * p.v[2].z, a.g * p.v[2].z);
      } else {
        sum += vec3f(l, dot(a.rg, p.v[2].zw), dot(a.ba, p.v[2].zw));
      }
    }
  }
  let v = vec4f(sum / f32(n * n), 1.0);
  let rgb = vec3f(dot(v, p.v[4]), dot(v, p.v[5]), dot(v, p.v[6]));
  return vec4f(to_709(rgb, i32(p.v[3].z)), 1.0);
}

@fragment fn fs_rgb(i: V) -> @location(0) vec4f {
  let n = max(i32(p.v[0].z), 1);
  var sum = vec4f(0.0);
  for (var y = 0; y < n; y++) {
    for (var x = 0; x < n; x++) {
      let off = ((vec2f(f32(x), f32(y)) + 0.5) / f32(n) - 0.5) * p.v[0].xy;
      sum += textureSampleLevel(t0, lin, turn(i.uv + off, i32(p.v[0].w)), 0.0);
    }
  }
  let c = sum / f32(n * n);
  let space = i32(p.v[3].z);
  if (space == 0) { return c; }
  let s = straight(c);
  return premul(vec4f(to_709(s.rgb, space), s.a));
}

fn from_2020(c: vec3f) -> vec3f {
  return vec3f(
    dot(c, vec3f(1.660491, -0.587641, -0.072850)),
    dot(c, vec3f(-0.124550, 1.132900, -0.008349)),
    dot(c, vec3f(-0.018151, -0.100579, 1.118730)));
}

// Épaule : rien ne change sous la moitié, puis le blanc du HDR rejoint doucement le nôtre.
fn shoulder(x: f32, peak: f32) -> f32 {
  let k = 0.5;
  if (x <= k) { return x; }
  let t = (x - k) / (1.0 - k);
  let m = (peak - k) / (1.0 - k);
  return min(k + (1.0 - k) * t * (1.0 + t / (m * m)) / (1.0 + t), 1.0);
}

// `c` en lumière relative : 1 vaut le blanc de référence, 203 candelas.
fn tone(c: vec3f, peak: f32) -> vec3f {
  let top = max(c.r, max(c.g, c.b));
  let mapped = c * (shoulder(top, peak) / max(top, 1e-6));
  // Les couleurs hors du Rec.709 se rapprochent du gris au lieu d'être coupées.
  let rgb = from_2020(mapped);
  let l = clamp(dot(mapped, vec3f(0.2627, 0.6780, 0.0593)), 0.0, 1.0);
  let low = min(rgb.r, min(rgb.g, rgb.b));
  let high = max(rgb.r, max(rgb.g, rgb.b));
  var k = 1.0;
  if (low < 0.0) { k = min(k, l / max(l - low, 1e-6)); }
  if (high > 1.0) { k = min(k, (1.0 - l) / max(high - l, 1e-6)); }
  return to_signal(mix(vec3f(l), rgb, k));
}

fn hlg(e: vec3f) -> vec3f {
  let c = clamp(e, vec3f(0.0), vec3f(1.0));
  let low = c * c / 3.0;
  let high = (exp((c - 0.55991073) / 0.17883277) + 0.28466892) / 12.0;
  return select(high, low, c <= vec3f(0.5));
}

fn pq(e: vec3f) -> vec3f {
  let x = pow(clamp(e, vec3f(0.0), vec3f(1.0)), vec3f(1.0 / 78.84375));
  return pow(max(x - 0.8359375, vec3f(0.0)) / (18.8515625 - 18.6875 * x), vec3f(1.0 / 0.1593017578125)) * 10000.0;
}

fn to_709(c: vec3f, space: i32) -> vec3f {
  switch space {
    case 1: { return to_signal(max(from_2020(to_linear(c)), vec3f(0.0))); }
    case 2: {
      let s = hlg(c);
      // Écran de référence de 1000 candelas : le gamma du système vaut 1,2.
      let y = dot(s, vec3f(0.2627, 0.6780, 0.0593));
      return tone(s * pow(max(y, 1e-6), 0.2) * 1000.0 / 203.0, 1000.0 / 203.0);
    }
    case 3: { return tone(pq(c) / 203.0, 1000.0 / 203.0); }
    default: { return c; }
  }
}

// ─── Assemblage ─────────────────────────────────────────────────────────────

fn cubic(uv: vec2f, sharp: bool) -> vec4f {
  // Agrandissement net (Catmull-Rom) ou lissé (B-spline), en neuf ou quatre prises.
  let size = size0();
  let x = uv * size - 0.5;
  let f = fract(x);
  let b = floor(x) + 0.5;
  if (!sharp) {
    let f2 = f * f; let f3 = f2 * f;
    let w0 = (1.0 - 3.0 * f + 3.0 * f2 - f3) / 6.0;
    let w1 = (4.0 - 6.0 * f2 + 3.0 * f3) / 6.0;
    let w3 = f3 / 6.0;
    let w2 = 1.0 - w0 - w1 - w3;
    let g0 = w0 + w1; let g1 = w2 + w3;
    let h0 = (b - 1.0 + w1 / g0) / size; let h1 = (b + 1.0 + w3 / g1) / size;
    return (textureSampleLevel(t0, lin, h0, 0.0) * g0.x + textureSampleLevel(t0, lin, vec2f(h1.x, h0.y), 0.0) * g1.x) * g0.y
      + (textureSampleLevel(t0, lin, vec2f(h0.x, h1.y), 0.0) * g0.x + textureSampleLevel(t0, lin, h1, 0.0) * g1.x) * g1.y;
  }
  let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
  let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
  let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
  let w3 = f * f * (-0.5 + 0.5 * f);
  let w12 = w1 + w2;
  let at = array<vec2f, 3>((b - 1.0) / size, (b + w2 / w12) / size, (b + 2.0) / size);
  let w = array<vec2f, 3>(w0, w12, w3);
  var sum = vec4f(0.0);
  for (var j = 0; j < 3; j++) {
    for (var i = 0; i < 3; i++) {
      sum += textureSampleLevel(t0, lin, vec2f(at[i].x, at[j].y), 0.0) * w[i].x * w[j].y;
    }
  }
  return max(sum, vec4f(0.0));
}

// v0, v1 : de la cible (en pixels) à l'image du clip (de 0 à 1). v2 : rognage. v3 : taille affichée, opacité, filtre.
@fragment fn fs_place(i: V) -> @location(0) vec4f {
  let at = vec3f(i.pos.xy, 1.0);
  let uv = vec2f(dot(at, p.v[0].xyz), dot(at, p.v[1].xyz));
  let edge = min(uv - p.v[2].xy, p.v[2].zw - uv) * p.v[3].xy + 0.5;
  let cover = clamp(edge.x, 0.0, 1.0) * clamp(edge.y, 0.0, 1.0);
  if (cover <= 0.0) { discard; }
  var c: vec4f;
  if (p.v[3].w > 1.5) {
    // Réduction : quatre prises dans le pixel.
    let dx = vec2f(p.v[0].x, p.v[1].x) * 0.25;
    let dy = vec2f(p.v[0].y, p.v[1].y) * 0.25;
    c = (textureSampleLevel(t0, lin, uv - dx - dy, 0.0) + textureSampleLevel(t0, lin, uv + dx - dy, 0.0)
      + textureSampleLevel(t0, lin, uv - dx + dy, 0.0) + textureSampleLevel(t0, lin, uv + dx + dy, 0.0)) * 0.25;
  } else if (p.v[3].w > 0.5) {
    c = cubic(uv, true);
  } else {
    c = textureSampleLevel(t0, lin, uv, 0.0);
  }
  return c * cover * p.v[3].z;
}

fn sat(c: vec3f) -> f32 { return max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b)); }
fn clip_color(c: vec3f) -> vec3f {
  let l = luma(c);
  let n = min(c.r, min(c.g, c.b));
  let x = max(c.r, max(c.g, c.b));
  var o = c;
  if (n < 0.0) { o = l + (o - l) * l / max(l - n, 1e-6); }
  if (x > 1.0) { o = l + (o - l) * (1.0 - l) / max(x - l, 1e-6); }
  return o;
}
fn set_luma(c: vec3f, l: f32) -> vec3f { return clip_color(c + (l - luma(c))); }
fn set_sat(c: vec3f, s: f32) -> vec3f {
  let n = min(c.r, min(c.g, c.b));
  let x = max(c.r, max(c.g, c.b));
  return select(vec3f(0.0), (c - n) * s / max(x - n, 1e-6), x > n);
}

fn blend(mode: i32, b: vec3f, s: vec3f) -> vec3f {
  let one = vec3f(1.0);
  switch mode {
    case 1: { return min(b, s); }
    case 2: { return b * s; }
    case 3: { return select(one - min(one, (one - b) / max(s, vec3f(1e-5))), one, b >= one); }
    case 4: { return max(b, s); }
    case 5: { return b + s - b * s; }
    case 6: { return select(min(one, b / max(one - s, vec3f(1e-5))), vec3f(0.0), b <= vec3f(0.0)); }
    case 7: { return min(b + s, one); }
    case 8: { return select(one - 2.0 * (one - b) * (one - s), 2.0 * b * s, b <= vec3f(0.5)); }
    case 9: {
      let d = select(sqrt(max(b, vec3f(0.0))), ((16.0 * b - 12.0) * b + 4.0) * b, b <= vec3f(0.25));
      return select(b + (2.0 * s - one) * (d - b), b - (one - 2.0 * s) * b * (one - b), s <= vec3f(0.5));
    }
    case 10: { return select(one - 2.0 * (one - b) * (one - s), 2.0 * b * s, s <= vec3f(0.5)); }
    case 11: { return abs(b - s); }
    case 12: { return b + s - 2.0 * b * s; }
    case 13: { return max(b - s, vec3f(0.0)); }
    case 14: { return set_luma(set_sat(s, sat(b)), luma(b)); }
    case 15: { return set_luma(set_sat(b, sat(s)), luma(b)); }
    case 16: { return set_luma(s, luma(b)); }
    case 17: { return set_luma(b, luma(s)); }
    default: { return s; }
  }
}

// t0 : le fond. t1 : le calque. v0 : mode.
@fragment fn fs_blend(i: V) -> @location(0) vec4f {
  let b = textureSampleLevel(t0, lin, i.uv, 0.0);
  let s = textureSampleLevel(t1, lin, i.uv, 0.0);
  let mixed = blend(i32(p.v[0].x), clamp(straight(b).rgb, vec3f(0.0), vec3f(1.0)), clamp(straight(s).rgb, vec3f(0.0), vec3f(1.0)));
  return vec4f(s.rgb * (1.0 - b.a) + b.rgb * (1.0 - s.a) + mixed * s.a * b.a, s.a + b.a * (1.0 - s.a));
}

// Entre l'image d'origine (t0) et l'image traitée (t1), selon un dosage et un masque (t2).
@fragment fn fs_mix(i: V) -> @location(0) vec4f {
  let k = p.v[0].x * textureSampleLevel(t2, lin, i.uv, 0.0).r;
  return mix(textureSampleLevel(t0, lin, i.uv, 0.0), textureSampleLevel(t1, lin, i.uv, 0.0), k);
}

@fragment fn fs_masked(i: V) -> @location(0) vec4f {
  return textureSampleLevel(t0, lin, i.uv, 0.0) * textureSampleLevel(t1, lin, i.uv, 0.0).r;
}

// ─── Masques et formes ──────────────────────────────────────────────────────

fn sd_box(q: vec2f, half_size: vec2f, r: f32) -> f32 {
  let d = abs(q) - half_size + r;
  return length(max(d, vec2f(0.0))) + min(max(d.x, d.y), 0.0) - r;
}
fn sd_ellipse(q: vec2f, r: vec2f) -> f32 {
  // Approchée, mais exacte au bord : c'est là qu'on la regarde.
  let k0 = length(q / r);
  let k1 = length(q / (r * r));
  return select(k0 * (k0 - 1.0) / max(k1, 1e-9), -min(r.x, r.y), k0 < 1e-6);
}
fn point_at(i: i32) -> vec2f {
  let v = p.v[8 + i / 2];
  return select(v.zw, v.xy, i % 2 == 0);
}
fn sd_polygon(q: vec2f, n: i32) -> f32 {
  var d = 1e9;
  var s = 1.0;
  var j = n - 1;
  for (var i = 0; i < n; i++) {
    let a = point_at(i); let b = point_at(j);
    let e = b - a; let w = q - a;
    let c = w - e * clamp(dot(w, e) / max(dot(e, e), 1e-9), 0.0, 1.0);
    d = min(d, dot(c, c));
    let u0 = q.y >= a.y;
    let u1 = q.y < b.y;
    let u2 = (e.x * w.y) > (e.y * w.x);
    if ((u0 && u1 && u2) || !(u0 || u1 || u2)) { s = -s; }
    j = i;
  }
  return s * sqrt(d);
}
fn sd_shape(kind: i32, q: vec2f, half_size: vec2f, r: f32, n: i32) -> f32 {
  switch kind {
    case 0: { return sd_box(q, half_size, min(r, min(half_size.x, half_size.y))); }
    case 1: { return sd_ellipse(q, max(half_size, vec2f(0.01))); }
    default: { return sd_polygon(q, n) - r; }
  }
}
fn spin(q: vec2f, a: f32) -> vec2f { let c = cos(a); let s = sin(a); return vec2f(q.x * c + q.y * s, q.y * c - q.x * s); }

// v0 : taille en pixels, centre. v1 : demi-taille, angle, bord. v2 : genre, opacité, inversé, nombre de points.
@fragment fn fs_mask(i: V) -> @location(0) vec4f {
  let q = spin(i.uv * p.v[0].xy - p.v[0].zw, p.v[1].z);
  let d = sd_shape(i32(p.v[2].x), q, p.v[1].xy, 0.0, i32(p.v[2].w));
  let feather = max(p.v[1].w, 0.5);
  let m = (1.0 - smoothstep(-feather, feather, d)) * p.v[2].y;
  return vec4f(select(m, 1.0 - m, p.v[2].z > 0.5));
}

// v0, v1 : comme un masque. v2 : genre, rayon, épaisseur du trait, points. v3 : remplissage. v4 : trait.
@fragment fn fs_shape(i: V) -> @location(0) vec4f {
  let q = i.uv * p.v[0].xy - p.v[0].zw;
  let d = sd_shape(i32(p.v[2].x), q, p.v[1].xy, p.v[2].y, i32(p.v[2].w));
  let fill = p.v[3] * clamp(0.5 - d, 0.0, 1.0);
  let w = p.v[2].z;
  let line = p.v[4] * clamp(0.5 + w * 0.5 - abs(d), 0.0, 1.0) * step(0.001, w);
  return line + fill * (1.0 - line.a);
}

// ─── Transitions ────────────────────────────────────────────────────────────

fn pick(second: bool, uv: vec2f) -> vec4f {
  if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) { return vec4f(0.0); }
  return select(textureSampleLevel(t0, lin, uv, 0.0), textureSampleLevel(t1, lin, uv, 0.0), second);
}
fn over(s: vec4f, b: vec4f) -> vec4f { return s + b * (1.0 - s.a); }
fn around(uv: vec2f, zoom: f32, angle: f32, aspect: f32) -> vec2f {
  var q = (uv - 0.5) * vec2f(aspect, 1.0) / zoom;
  q = spin(q, angle);
  return q / vec2f(aspect, 1.0) + 0.5;
}

// t0 : ce qui part. t1 : ce qui arrive. v0 : genre, avancement, présence de chaque côté. v1 : proportions, hauteur.
@fragment fn fs_transition(i: V) -> @location(0) vec4f {
  let k = p.v[0].y;
  let e = k * k * (3.0 - 2.0 * k);
  let has = p.v[0].zw;
  let uv = i.uv;
  let a = pick(false, uv);
  let b = pick(true, uv);
  let kind = i32(p.v[0].x);
  switch kind {
    // Par une couleur : l'un s'y fond, l'autre en sort.
    case 1, 2: {
      let tone = select(0.0, 1.0, kind == 2);
      var x = k * 2.0;
      if (has.x < 0.5) { x = 1.0 + k; }
      if (has.y < 0.5) { x = k; }
      let c = select(a, b, x > 1.0);
      let m = select(x, 2.0 - x, x > 1.0);
      return vec4f(mix(c.rgb, vec3f(tone * c.a), m), c.a);
    }
    case 3, 4, 5, 6: {
      let dir = array<vec2f, 4>(vec2f(1.0, 0.0), vec2f(-1.0, 0.0), vec2f(0.0, 1.0), vec2f(0.0, -1.0))[kind - 3];
      if (has.y < 0.5) { return pick(false, uv + dir * e); }
      return over(pick(true, uv - dir * (1.0 - e)), a);
    }
    case 7, 8: {
      let dir = vec2f(select(1.0, -1.0, kind == 8), 0.0);
      return over(pick(true, uv - dir * (1.0 - e)), pick(false, uv + dir * e));
    }
    case 9, 10: {
      let x = select(1.0 - uv.x, uv.x, kind == 10);
      return mix(a, b, 1.0 - smoothstep(-0.01, 0.01, x - (k * 1.02 - 0.01)));
    }
    case 11: {
      let q = (uv - 0.5) * vec2f(p.v[1].x, 1.0);
      let r = e * 0.5 * length(vec2f(p.v[1].x, 1.0)) * 1.02;
      return mix(a, b, clamp((r - length(q)) * p.v[1].y + 0.5, 0.0, 1.0));
    }
    case 12: {
      let out = pick(false, around(uv, 1.0 + e * 0.8, 0.0, p.v[1].x));
      let inn = pick(true, around(uv, 1.0 - (1.0 - e) * 0.35, 0.0, p.v[1].x));
      return mix(out, inn, smoothstep(0.25, 0.75, k));
    }
    case 14: {
      let out = pick(false, around(uv, 1.0 + e * 1.5, e * 1.6, p.v[1].x));
      let inn = pick(true, around(uv, 1.0 + (1.0 - e) * 1.5, (e - 1.0) * 1.6, p.v[1].x));
      return mix(out, inn, smoothstep(0.3, 0.7, k));
    }
    default: { return mix(a, b, k); }
  }
}

// ─── Sorties ────────────────────────────────────────────────────────────────

fn seen(uv: vec2f) -> vec3f { return clamp(textureSampleLevel(t0, lin, uv, 0.0).rgb, vec3f(0.0), vec3f(1.0)); }
fn chroma(uv: vec2f) -> vec2f {
  // La couleur est calée sur la colonne de gauche : poids 1, 2, 1.
  let dx = vec2f(0.5 / size0().x, 0.0);
  let c = (seen(uv - dx) + seen(uv + dx)) * 0.5;
  let y = luma(c);
  return vec2f((c.b - y) / 1.8556, (c.r - y) / 1.5748);
}
// v0 : pas d'un pixel de la source, en part d'image ; v0.z : couleur sur la moitié des lignes.
fn chroma_at(pos: vec2f) -> vec2f {
  let size = size0();
  let x = floor(pos.x) * 2.0 + 0.5;
  let y = select(floor(pos.y) + 0.5, floor(pos.y) * 2.0 + 1.0, p.v[0].z > 0.5);
  return chroma(vec2f(x, y) / size);
}
@fragment fn fs_y8(i: V) -> @location(0) vec4f { return vec4f((16.0 + 219.0 * luma(seen(i.uv))) / 255.0); }
@fragment fn fs_uv8(i: V) -> @location(0) vec4f { return vec4f((128.0 + 224.0 * chroma_at(i.pos.xy)) / 255.0, 0.0, 1.0); }
@fragment fn fs_y10(i: V) -> @location(0) vec4u { return vec4u(u32(round(64.0 + 876.0 * luma(seen(i.uv))))); }
@fragment fn fs_uv10(i: V) -> @location(0) vec4u { return vec4u(vec2u(round(512.0 + 896.0 * chroma_at(i.pos.xy))), 0u, 1u); }
@fragment fn fs_rgba(i: V) -> @location(0) vec4f {
  let c = textureSampleLevel(t0, lin, i.uv, 0.0);
  return vec4f(clamp(straight(c).rgb, vec3f(0.0), vec3f(1.0)), c.a);
}

// À l'écran. v0, v1 : comme `fs_place`. v2 : couleur autour. v3 : taille affichée, filtre.
@fragment fn fs_screen(i: V) -> @location(0) vec4f {
  let at = vec3f(i.pos.xy, 1.0);
  let uv = vec2f(dot(at, p.v[0].xyz), dot(at, p.v[1].xyz));
  let edge = min(uv, 1.0 - uv) * p.v[3].xy + 0.5;
  let cover = clamp(edge.x, 0.0, 1.0) * clamp(edge.y, 0.0, 1.0);
  var c = vec4f(0.0);
  if (cover > 0.0) {
    if (p.v[3].w > 1.5) {
      let dx = vec2f(p.v[0].x, 0.0) * 0.25;
      let dy = vec2f(0.0, p.v[1].y) * 0.25;
      c = (textureSampleLevel(t0, lin, uv - dx - dy, 0.0) + textureSampleLevel(t0, lin, uv + dx - dy, 0.0)
        + textureSampleLevel(t0, lin, uv - dx + dy, 0.0) + textureSampleLevel(t0, lin, uv + dx + dy, 0.0)) * 0.25;
    } else if (p.v[3].w > 0.5) {
      // Très agrandi : on veut voir les pixels.
      c = textureLoad(t0, vec2i(clamp(uv * size0(), vec2f(0.0), size0() - 1.0)), 0);
    } else {
      c = textureSampleLevel(t0, lin, uv, 0.0);
    }
  }
  return vec4f(mix(p.v[2].rgb, clamp(c.rgb, vec3f(0.0), vec3f(1.0)), cover), 1.0);
}

struct Stroke { @builtin(position) pos: vec4f, @location(0) at: vec2f, @location(1) @interpolate(flat) ab: vec4f, @location(2) @interpolate(flat) color: vec4f, @location(3) @interpolate(flat) r: f32 };
@vertex fn vs_stroke(@builtin(vertex_index) i: u32, @location(0) ab: vec4f, @location(1) color: vec4f, @location(2) shape: vec4f) -> Stroke {
  // `shape` : rayon, puis taille de la cible.
  let d = ab.zw - ab.xy;
  let along = select(vec2f(1.0, 0.0), normalize(d), dot(d, d) > 1e-6);
  let side = vec2f(-along.y, along.x);
  let r = shape.x + 1.0;
  let u = f32(i & 1u); let v = f32((i >> 1u) & 1u);
  let at = mix(ab.xy - along * r, ab.zw + along * r, u) + side * r * (v * 2.0 - 1.0);
  return Stroke(vec4f(at / shape.yz * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0), at, ab, color, shape.x);
}
@fragment fn fs_stroke(i: Stroke) -> @location(0) vec4f {
  let d = i.ab.zw - i.ab.xy;
  let w = i.at - i.ab.xy;
  let q = w - d * clamp(dot(w, d) / max(dot(d, d), 1e-6), 0.0, 1.0);
  return premul(i.color) * clamp(i.r - length(q) + 0.5, 0.0, 1.0);
}
