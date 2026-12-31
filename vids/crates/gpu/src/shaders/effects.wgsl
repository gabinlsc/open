// Effets d'image. Chacun reçoit et rend des couleurs prémultipliées ; les réglages arrivent dans `p.v`.

fn read(i: V) -> vec4f { return straight(textureSampleLevel(t0, lin, i.uv, 0.0)); }
fn done(rgb: vec3f, a: f32) -> vec4f { return vec4f(max(rgb, vec3f(0.0)) * a, a); }

// v0 : exposition, contraste, hautes lumières, ombres. v1 : blancs, noirs, vibrance, saturation. v2 : balance.
@fragment fn fs_grade(i: V) -> @location(0) vec4f {
  let s = read(i);
  var c = s.rgb;
  if (p.v[0].x != 0.0 || any(p.v[2].rgb != vec3f(1.0))) {
    c = to_signal(to_linear(c) * p.v[2].rgb * exp2(p.v[0].x));
  }
  // Noirs et blancs : les deux bouts de l'échelle.
  let black = -p.v[1].y * 0.15;
  let white = 1.0 - p.v[1].x * 0.25;
  c = (c - black) / max(white - black, 0.05);
  let l = luma(c);
  if (p.v[0].z != 0.0 || p.v[0].w != 0.0) {
    let high = smoothstep(0.35, 0.95, l) * p.v[0].z;
    let low = (1.0 - smoothstep(0.0, 0.55, l)) * p.v[0].w;
    c *= exp2(high * 0.7 + low * 1.1);
  }
  let k = p.v[0].y;
  if (k > 0.0) {
    let g = exp2(k);
    let x = clamp(c, vec3f(0.0), vec3f(1.0));
    let pivot = 0.435;
    c = select(1.0 - (1.0 - pivot) * pow((1.0 - x) / (1.0 - pivot), vec3f(g)), pivot * pow(x / pivot, vec3f(g)), x < vec3f(pivot));
  } else if (k < 0.0) {
    c = 0.435 + (c - 0.435) * (1.0 + k * 0.75);
  }
  let y = luma(c);
  let have = clamp(sat(c), 0.0, 1.0);
  c = mix(vec3f(y), c, max(1.0 + p.v[1].w + p.v[1].z * (1.0 - have) * 0.9, 0.0));
  return done(c, s.a);
}

fn wheel(v: vec4f) -> vec3f {
  // x : du bleu au jaune. y : du vert au magenta. z : lumière.
  return v.x * vec3f(0.25, 0.25, -0.5) + v.y * vec3f(0.25, -0.5, 0.25) + v.z * 0.5;
}
@fragment fn fs_wheels(i: V) -> @location(0) vec4f {
  let s = read(i);
  var c = s.rgb;
  c = c * (1.0 + wheel(p.v[2]));
  c = c + wheel(p.v[0]) * 0.6 * (1.0 - c);
  c = pow(max(c, vec3f(0.0)), 1.0 / max(1.0 + wheel(p.v[1]), vec3f(0.1)));
  return done(c, s.a);
}

// t1 : table de 1024 valeurs.
@fragment fn fs_curves(i: V) -> @location(0) vec4f {
  let s = read(i);
  let c = clamp(s.rgb, vec3f(0.0), vec3f(1.0));
  let x = (c * 1023.0 + 0.5) / 1024.0;
  let o = vec3f(textureSampleLevel(t1, lin, vec2f(x.r, 0.5), 0.0).r, textureSampleLevel(t1, lin, vec2f(x.g, 0.5), 0.0).g,
    textureSampleLevel(t1, lin, vec2f(x.b, 0.5), 0.0).b);
  return done(mix(s.rgb, o, p.v[0].x), s.a);
}

fn to_hsl(c: vec3f) -> vec3f {
  let x = max(c.r, max(c.g, c.b)); let n = min(c.r, min(c.g, c.b));
  let d = x - n; let l = (x + n) * 0.5;
  if (d < 1e-5) { return vec3f(0.0, 0.0, l); }
  var h = 0.0;
  if (x == c.r) { h = (c.g - c.b) / d; } else if (x == c.g) { h = 2.0 + (c.b - c.r) / d; } else { h = 4.0 + (c.r - c.g) / d; }
  return vec3f(fract(h / 6.0 + 1.0), d / max(1.0 - abs(2.0 * l - 1.0), 1e-5), l);
}
fn from_hsl(c: vec3f) -> vec3f {
  let k = clamp(abs(fract(c.x + vec3f(0.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0) - 1.0, vec3f(0.0), vec3f(1.0));
  return c.z + c.y * (k - 0.5) * (1.0 - abs(2.0 * c.z - 1.0));
}
// v0 à v7 : décalage de teinte, saturation et luminosité de chaque famille ; w : son angle.
@fragment fn fs_hues(i: V) -> @location(0) vec4f {
  let s = read(i);
  let c = clamp(s.rgb, vec3f(0.0), vec3f(1.0));
  var h = to_hsl(c);
  var change = vec3f(0.0);
  for (var k = 0; k < 8; k++) {
    let here = p.v[k].w;
    let next = p.v[(k + 1) % 8].w + select(0.0, 1.0, k == 7);
    let x = h.x + select(0.0, 1.0, h.x < here && k == 7);
    if (x >= here && x < next) {
      let f = (x - here) / (next - here);
      change = mix(p.v[k].xyz, p.v[(k + 1) % 8].xyz, f * f * (3.0 - 2.0 * f));
    }
  }
  let y = luma(c);
  let weight = smoothstep(0.02, 0.2, sat(c));
  h.x = fract(h.x + change.x * weight / 12.0 + 1.0);
  h.y = clamp(h.y * (1.0 + change.y), 0.0, 1.0);
  var o = from_hsl(h);
  // Changer de teinte ne change pas la lumière.
  o = o + (y - luma(o));
  o *= exp2(change.z * weight);
  return done(o, s.a);
}

// v0 : dosage, taille du cube. v1, v2 : bornes.
@fragment fn fs_lut(i: V) -> @location(0) vec4f {
  let s = read(i);
  let n = p.v[0].y;
  let c = clamp((s.rgb - p.v[1].rgb) / max(p.v[2].rgb - p.v[1].rgb, vec3f(1e-5)), vec3f(0.0), vec3f(1.0));
  let o = textureSampleLevel(cube, lin, (c * (n - 1.0) + 0.5) / n, 0.0).rgb;
  return done(mix(s.rgb, o, p.v[0].x), s.a);
}

fn cbcr(c: vec3f) -> vec2f { let y = luma(c); return vec2f((c.b - y) / 1.8556, (c.r - y) / 1.5748); }
// v0 : couleur à retirer. v1 : tolérance, douceur, reflets.
@fragment fn fs_key(i: V) -> @location(0) vec4f {
  let s = read(i);
  let key = cbcr(p.v[0].rgb);
  let size = max(length(key), 0.02);
  let dir = key / size;
  // Un peu de voisinage : la couleur d'une vidéo est deux fois moins fine que sa lumière.
  let px = 1.0 / size0();
  var c = cbcr(s.rgb) * 2.0;
  c += cbcr(straight(textureSampleLevel(t0, lin, i.uv + vec2f(px.x, 0.0), 0.0)).rgb) + cbcr(straight(textureSampleLevel(t0, lin, i.uv - vec2f(px.x, 0.0), 0.0)).rgb);
  c += cbcr(straight(textureSampleLevel(t0, lin, i.uv + vec2f(0.0, px.y), 0.0)).rgb) + cbcr(straight(textureSampleLevel(t0, lin, i.uv - vec2f(0.0, px.y), 0.0)).rgb);
  c /= 6.0;
  // Ce qui compte est la part de couleur du fond, qu'il soit bien ou mal éclairé.
  let along = dot(c, dir);
  let across = abs(dot(c, vec2f(-dir.y, dir.x)));
  let d = max(size - along, 0.0) + across * 1.2;
  let edge = size * (0.15 + p.v[1].x * 1.1);
  let a = smoothstep(edge, edge + size * (0.04 + p.v[1].y * 0.8), d);
  // Reflets : on retire l'excès de la couleur du fond, en gardant la lumière.
  let excess = max(dot(cbcr(s.rgb), dir), 0.0) * p.v[1].z;
  let r = excess * dir * -1.0;
  let y = luma(s.rgb);
  let m = cbcr(s.rgb) + r;
  let o = vec3f(y + 1.5748 * m.y, y - 0.1873 * m.x - 0.4681 * m.y, y + 1.8556 * m.x);
  return done(o, s.a * a);
}

// Flou gaussien d'une direction. v0 : pas, écart type en pixels, rayon. v1.x : bords transparents.
fn tap(uv: vec2f) -> vec4f { return textureSampleLevel(t0, lin, uv, 0.0); }
@fragment fn fs_gauss(i: V) -> @location(0) vec4f {
  let step = p.v[0].xy;
  let g = -0.5 / (p.v[0].z * p.v[0].z);
  var sum = tap(i.uv);
  var total = 1.0;
  let n = i32(p.v[0].w);
  for (var k = 1; k <= n; k += 2) {
    // Deux voisins d'un coup, à leur centre de gravité.
    let a = f32(k); let b = a + 1.0;
    let wa = exp(a * a * g); let wb = exp(b * b * g);
    let w = wa + wb;
    let o = step * (a * wa + b * wb) / max(w, 1e-12);
    sum += (tap(i.uv + o) + tap(i.uv - o)) * w;
    total += 2.0 * w;
  }
  return sum / total;
}
@fragment fn fs_smooth(i: V) -> @location(0) vec4f { return cubic(i.uv, false); }

// v0 : côté des pavés, en part d'image.
@fragment fn fs_mosaic(i: V) -> @location(0) vec4f {
  let cell = (floor(i.uv / p.v[0].xy) + 0.5) * p.v[0].xy;
  var sum = vec4f(0.0);
  for (var y = 0; y < 4; y++) { for (var x = 0; x < 4; x++) {
    sum += tap(clamp(cell + (vec2f(f32(x), f32(y)) - 1.5) / 4.0 * p.v[0].xy, vec2f(0.0), vec2f(1.0)));
  } }
  return sum / 16.0;
}

// t1 : la même image, floue.
@fragment fn fs_sharpen(i: V) -> @location(0) vec4f {
  let a = tap(i.uv);
  let d = luma(a.rgb - textureSampleLevel(t1, lin, i.uv, 0.0).rgb);
  return vec4f(max(a.rgb + d * p.v[0].x, vec3f(0.0)), a.a);
}

@fragment fn fs_bright(i: V) -> @location(0) vec4f {
  let a = tap(i.uv);
  return a * smoothstep(p.v[0].x - 0.1, p.v[0].x + 0.1, luma(a.rgb));
}
@fragment fn fs_glow(i: V) -> @location(0) vec4f {
  let a = tap(i.uv);
  let g = textureSampleLevel(t1, lin, i.uv, 0.0) * p.v[0].x;
  return vec4f(a.rgb + g.rgb * max(1.0 - a.rgb, vec3f(0.0)), max(a.a, min(g.a, 1.0)));
}

fn hash(q: vec3f) -> f32 {
  var v = fract(q * vec3f(0.1031, 0.1030, 0.0973));
  v += dot(v, v.yzx + 33.33);
  return fract((v.x + v.y) * v.z);
}
fn noise(q: vec2f, seed: f32) -> f32 {
  let b = floor(q); let f = smoothstep(vec2f(0.0), vec2f(1.0), fract(q));
  let r = vec4f(hash(vec3f(b, seed)), hash(vec3f(b + vec2f(1.0, 0.0), seed)), hash(vec3f(b + vec2f(0.0, 1.0), seed)), hash(vec3f(b + 1.0, seed)));
  return mix(mix(r.x, r.y, f.x), mix(r.z, r.w, f.x), f.y) - 0.5;
}
// v0 : force, grains par largeur et par hauteur, graine.
@fragment fn fs_grain(i: V) -> @location(0) vec4f {
  let s = read(i);
  let l = clamp(luma(s.rgb), 0.0, 1.0);
  let g = noise(i.uv * p.v[0].yz, p.v[0].w) + 0.5 * noise(i.uv * p.v[0].yz * 1.9 + 7.0, p.v[0].w);
  // Le grain se voit surtout dans les tons moyens, comme sur une pellicule.
  return done(s.rgb + g * p.v[0].x * (0.25 + 3.0 * l * (1.0 - l)), s.a);
}

// v0 : force, taille, douceur, proportions.
@fragment fn fs_vignette(i: V) -> @location(0) vec4f {
  let s = tap(i.uv);
  let q = (i.uv - 0.5) * 2.0 / vec2f(1.0, 1.0);
  let d = length(q) / 1.41421;
  let k = smoothstep(p.v[0].y, p.v[0].y + p.v[0].z, d) * p.v[0].x;
  if (k >= 0.0) { return vec4f(s.rgb * (1.0 - k), s.a); }
  return vec4f(mix(s.rgb, vec3f(s.a), -k), s.a);
}
