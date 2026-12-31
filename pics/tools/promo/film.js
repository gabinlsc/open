// Le film : 31 secondes, 120 battements par minute. Tous les écrans sont de vraies captures (parcours/tournage.mjs). Chaque image est une fonction pure de son numéro (ni minuteur, ni
// transition CSS), et le temps se compte en battements : tout ce qui bouge tombe sur la musique (voir musique.py).
const IPS = 60;
const TEMPS = 62; // durée du film, en battements d'une demi-seconde
const [PRUNE, NUIT, PALE, LILAS, SOLEIL, ROSE, ENCRE] = ["#5E2370", "#3B1248", "#F1E4F6", "#D3A6E3", "#FFC93C", "#FF8FA3", "#220A2B"];

const borne = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v));
const part = (t, a, b) => borne((t - a) / (b - a));
const entre = (a, b, t) => a + (b - a) * t;
const doux = (t) => (t < 0.5 ? 4 * t * t * t : 1 - (-2 * t + 2) ** 3 / 2);
const vif = (t) => 1 - (1 - t) ** 4;
/** De 0 à 1 en dépassant un peu, comme un ressort ; `t` en battements depuis l'impact. */
const ressort = (t, raideur = 9, frein = 4.5) => (t <= 0 ? 0 : 1 - Math.exp(-frein * t) * Math.cos(raideur * t));
/** Secousse qui s'éteint : écrasement, tremblement. */
const choc = (t, raideur = 14, frein = 6) => (t < 0 ? 0 : Math.exp(-frein * t) * Math.cos(raideur * t));

const scene = document.getElementById("scene");
const el = (parent, tag, css = {}, attrs = {}) => {
  const e = document.createElement(tag);
  Object.assign(e.style, css);
  for (const [k, v] of Object.entries(attrs)) e[k] = v;
  parent.appendChild(e);
  return e;
};
const pose = (e, { x = 0, y = 0, s = 1, sx = s, sy = s, r = 0, o = 1 } = {}) => {
  e.style.transform = `translate(${x}px,${y}px) rotate(${r}deg) scale(${sx},${sy})`;
  e.style.opacity = o;
  e.style.visibility = o > 0 && sx > 0.001 && sy > 0.001 ? "visible" : "hidden";
};
const voir = (e, oui) => (e.style.visibility = oui ? "visible" : "hidden");

/** Un mot, centré sur (x, y). Les lettres sont séparées pour pouvoir rebondir une à une. */
const dit = (fr, en) => (EN ? en : fr);
function mot(parent, texte, taille, couleur, x, y, ancre = 0.5) {
  const e = el(parent, "div", { fontSize: `${taille}px`, color: couleur }, { className: "mot" });
  e.lettres = [...texte].map((c) => el(e, "i", {}, { textContent: c }));
  Object.assign(e, { x, y, ancre });
  return e;
}
/** Place un mot ; `k` son échelle, `dx`/`dy` son décalage. */
const dire = (m, { k = 1, dx = 0, dy = 0, r = 0, o = 1 } = {}) => {
  m.largeur ??= m.offsetWidth;
  m.hauteur ??= m.offsetHeight;
  pose(m, { x: m.x - m.largeur * m.ancre + dx, y: m.y - m.hauteur / 2 + dy, s: k, r, o });
};
/** Un mot qui tombe d'un coup sur le temps `a`. */
const claque = (m, b, a, options = {}) => dire(m, { ...options, k: (options.k ?? 1) * (b < a ? 0 : 1 + 0.45 * Math.exp(-14 * (b - a)) * Math.cos(9 * (b - a))), o: b < a ? 0 : 1 });
/** Les lettres sautent l'une après l'autre. */
const vague = (m, b, a, hauteur = 60, retard = 0.06) =>
  m.lettres.forEach((l, i) => {
    const t = b - a - i * retard;
    l.style.transform = `translateY(${t > 0 && t < 0.6 ? -hauteur * Math.sin((t / 0.6) * Math.PI) : 0}px)`;
  });

/** Le O d'Open : les quatre quarts du logo. `quarts[i]` se déplacent un à un, en unités d'un dessin de 64. */
const VERS_O = [180, -180, -90, 90];
const QUARTS = ["M21.2 15H31.2A16.2 16.2 0 0 1 15 31.2V21.2A6.2 6.2 0 0 0 21.2 15Z", "M42.8 15H32.8A16.2 16.2 0 0 0 49 31.2V21.2A6.2 6.2 0 0 1 42.8 15Z", "M25 49H15A16.2 16.2 0 0 1 31.2 32.8V42.8A6.2 6.2 0 0 0 25 49Z", "M39 49H49A16.2 16.2 0 0 0 32.8 32.8V42.8A6.2 6.2 0 0 1 39 49Z"];
const rondo = (parent) => {
  const e = el(parent, "div", { left: "-320px", top: "-320px", width: "640px", height: "640px", transformOrigin: "320px 320px" }, {
    innerHTML: `<svg width="640" height="640" viewBox="0 0 64 64" style="overflow:visible">${QUARTS.map((d) => `<g><path d="${d}"/></g>`).join("")}</svg>`,
  });
  e.quarts = [...e.querySelectorAll("g")];
  e.traits = [...e.querySelectorAll("path")];
  for (const x of [...e.quarts, ...e.traits]) x.style.position = "static";
  e.traits.forEach((t, i) => Object.assign(t.style, { transformBox: "fill-box", transformOrigin: "center", transform: `rotate(${VERS_O[i]}deg)` }));
  return e;
};
/** Le O posé en (x, y), de rayon `r`. `ecrase` l'aplatit en gardant son volume, le bas restant au sol. */
const rouler = (e, x, y, r, couleur, { rot = 0, ecrase = 0, o = 1 } = {}) => {
  const k = r / 170;
  pose(e, { x, y: y + r * ecrase, sx: k * (1 + ecrase * 0.8), sy: k * (1 - ecrase), r: 0, o });
  e.firstChild.style.position = "static";
  e.firstChild.style.transform = `rotate(${rot}deg)`;
  e.traits.forEach((t) => (t.style.fill = couleur));
};

/** Le décor : les quarts de la marque, qui tournent d'un cran à chaque demi-temps. */
const CLAIRS = { [PRUNE]: "#6E2C84", [NUIT]: "#4C1A5D", [ROSE]: "#FFA3B2", [SOLEIL]: "#FFD562", [LILAS]: "#DDB6EA" };
function decor(parent) {
  const e = el(parent, "div", { inset: 0 });
  const quarts = Array.from({ length: 8 }, () => quart(e, 540, "#000"));
  return (b, couleur) => {
    e.style.background = couleur;
    quarts.forEach((q, i) => {
      const cran = Math.floor(b) + vif(part(b % 1, 0, 0.6));
      q.style.transform = `translate(${(i % 4) * 540 - 120}px,${(i >> 2) * 540}px) rotate(${(i % 2 ? 90 : -90) * (cran + i)}deg)`;
      q.querySelector("path").style.fill = CLAIRS[couleur];
    });
  };
}

/** Une fenêtre de l'appli : plusieurs captures superposées, dont une seule se voit. */
function fenetre(parent, noms, arrondi = 20) {
  const e = el(parent, "div", { left: 0, top: 0, width: "1920px", height: "1080px", transformOrigin: "0 0", borderRadius: `${arrondi}px`, overflow: "hidden" });
  e.vues = Object.fromEntries(noms.map((n) => [n, el(e, "img", { width: "1920px", height: "1080px" }, { className: "img", src: `${ECRANS}/${n}.jpg` })]));
  /** Montre `nom`, par-dessus `avant` tant que le rond (rayon `r`, centre x, y) ne l'a pas recouvert. */
  e.montrer = (nom, avant = nom, r = Infinity, x = 0, y = 0) => {
    for (const [n, v] of Object.entries(e.vues)) {
      v.style.visibility = n === nom || n === avant ? "visible" : "hidden";
      v.style.zIndex = n === nom ? 2 : 1;
      v.style.clipPath = n === nom && r < 2400 ? `circle(${r}px at ${x}px ${y}px)` : "none";
    }
  };
  return e;
}
/** La caméra : à chaque repère [temps, x, y, zoom], elle vise d'un coup ce point de la fenêtre, puis avance doucement. */
function cadrer(e, b, reperes, { duree = 0.6, elan = 0.012, dx = 0, dy = 0, r = 0 } = {}) {
  let i = reperes.findLastIndex((q) => b >= q[0]);
  i = Math.max(i, 0);
  const [vers, de] = [reperes[i], reperes[Math.max(i - 1, 0)]];
  const t = doux(part(b, vers[0], vers[0] + duree));
  const [x, y, k0] = [1, 2, 3].map((n) => entre(de[n], vers[n], t));
  const k = k0 * (1 + elan * (b - vers[0]));
  // Vue de loin, la fenêtre est centrée ; de près, on ne sort pas de ses bords.
  const libre = (centre, taille) => (taille * k <= taille ? (taille - taille * k) / 2 : borne(taille / 2 - centre * k, taille - taille * k, 0));
  const [tx, ty] = [libre(x, 1920) + dx, libre(y, 1080) + dy];
  e.style.transform = `translate(${tx}px,${ty}px) rotate(${r}deg) scale(${k})`;
  e.style.borderRadius = `${k > 1.02 ? 0 : 20}px`;
  return (px, py) => [tx + px * k, ty + py * k];
}
const milieu = (nom, cle) => {
  const c = PLAN[nom].cibles[cle];
  return [c.x + c.w / 2, c.y + c.h / 2];
};
/** Le curseur va de cible en cible ; il arrive un peu avant chaque clic. */
const promener = (c, b, versEcran, etapes, o = 1) => {
  let [x, y] = etapes[0].slice(1);
  for (const [clic, px, py] of etapes.slice(1)) {
    const t = doux(part(b, clic - 0.75, clic - 0.12));
    [x, y] = [entre(x, px, t), entre(y, py, t)];
  }
  viser(c, ...versEcran(x + 6, y + 8), b, etapes.slice(1).map((e) => e[0]), o);
};

/** Une légende sur sa plaque, qui saute au temps `a` et file au temps `z`. */
function legende(parent, texte, x, y, fond, couleur, taille = 150) {
  const p = el(parent, "div", { left: 0, top: 0, background: fond, zIndex: 8 });
  const m = mot(parent, texte, taille, couleur, x, y);
  m.style.zIndex = 9;
  return (b, a, z = 99, penche = -3) => {
    m.largeur ??= m.offsetWidth;
    const [w, h] = [m.largeur + taille * 0.9, taille * 1.5];
    Object.assign(p.style, { width: `${w}px`, height: `${h}px`, borderRadius: `${h / 2}px ${h / 6}px ${h / 2}px ${h / 6}px` });
    const s = b < a ? 0 : ressort(b - a, 9, 5);
    const sort = part(b, z, z + 0.5) ** 2;
    const [r, dy] = [penche * s, 700 * sort];
    pose(p, { x: x - w / 2, y: y - h / 2 + dy, s, r, o: s > 0 && sort < 1 ? 1 : 0 });
    dire(m, { k: s, r, dy: dy - taille * 0.03, o: s > 0 && sort < 1 ? 1 : 0 });
    vague(m, b, a + 1, taille * 0.2, 0.04);
  };
}

const CURSEUR = `<svg width="92" height="110" viewBox="0 0 46 55"><path d="M4 3v39.5c0 1.6 1.9 2.4 3 1.3l8.6-8.4 6.2 14.4c.5 1.1 1.7 1.6 2.8 1.1l4.9-2.1c1.1-.5 1.6-1.7 1.1-2.8L24.500 32h11.700c1.600 0 2.400-1.900 1.300-3L7 1.800C5.900.7 4 1.400 4 3Z" fill="#fff" stroke="#220A2B" stroke-width="2.600" stroke-linejoin="round"/></svg>`;
const curseur = (parent) => el(parent, "div", { left: 0, top: 0, width: "92px", height: "110px", transformOrigin: "8px 6px", zIndex: 5 }, { innerHTML: CURSEUR });
/** La pointe du curseur en (x, y) ; il s'enfonce au clic. */
const viser = (c, x, y, b, clics = [], o = 1) => {
  const appui = Math.max(0, ...clics.map((a) => 1 - Math.abs(b - a) / 0.16));
  pose(c, { x: x - 8, y: y - 6, s: 1 - 0.18 * appui, r: -6 * appui, o });
};

/** Un quart de la marque : une arche posée dans l'un des coins d'un carré. */
const quart = (parent, cote, couleur) => el(parent, "div", { left: 0, top: 0, width: `${cote}px`, height: `${cote}px` }, { innerHTML: `<svg width="${cote}" height="${cote}" viewBox="0 0 100 100"><path d="M64 100H0A100 100 0 0 1 100 0V64A36 36 0 0 0 64 100Z" fill="${couleur}"/></svg>` });

const plans = [];
/** Un plan visible de `a` à `z` (en battements) ; `monter` le construit et rend sa fonction d'image. */
const plan = (a, z, fond, monter) => {
  const e = el(scene, "div", { background: fond }, { className: "plan" });
  plans.push({ a, z, e, image: monter(e) });
};

// ——— 0 à 4 : les quatre quarts tombent un à un et forment le O. On passe au travers.
plan(0, 4.2, "transparent", (p) => {
  p.style.zIndex = 2;
  const fond = el(p, "div", { inset: 0, background: PRUNE });
  const o = rondo(p);
  const CHUTES = [[1, 3], [2, 2], [3, 0], [3.5, 1]]; // le temps d'arrivée de chaque quart : ceux du bas d'abord
  return (b) => {
    let ecrase = 0;
    for (const [n] of CHUTES) if (b >= n) ecrase = 0.16 * choc(b - n, 13, 7);
    const plonge = part(b, 3.75, 4.2) ** 3;
    rouler(o, 960, 540, 300 * (1 + 24 * plonge), "#fff", { ecrase });
    for (const [n, i] of CHUTES) {
      const t = part(b, n - 1, n);
      o.quarts[i].style.transform = `translate(${(i % 2 ? 9 : -9) * (1 - t)}px,${-62 * (1 - t * t)}px) rotate(${(i % 2 ? 200 : -200) * (1 - t)}deg)`;
      o.quarts[i].style.transformOrigin = "32px 32px";
      o.quarts[i].style.opacity = b < n - 1 ? 0 : 1;
    }
    o.traits[1].style.fill = SOLEIL;
    // Le trou du O laisse voir la suite.
    const trou = plonge > 0 ? 108 * (1 + 24 * plonge) : 0;
    fond.style.maskImage = trou ? `radial-gradient(circle at 960px 540px, transparent ${trou}px, #000 ${trou + 1}px)` : "none";
  };
});

// ——— 3,75 à 12 : un lac un peu gris, l'appli autour, et le bouton « Auto ».
const LAC = [789, 548]; // le centre de la photo, dans la fenêtre
plan(3.75, 12, PRUNE, (p) => {
  const fond = decor(p);
  const f = fenetre(p, ["lac-gris"]);
  const mots = [mot(p, dit("Un lac", "This lake"), 270, "#fff", 130, 290, 0), mot(p, dit("un peu", "is a bit"), 270, "#fff", 130, 550, 0), mot(p, dit("gris.", "gray."), 270, "#fff", 130, 810, 0)];
  const c = curseur(p);
  const [bx, by] = milieu("lac-gris", "auto");
  return (b) => {
    fond(b, PRUNE);
    f.montrer("lac-gris");
    const tremble = 5 * part(b, 10.6, 11.9);
    const ecran = cadrer(f, b, [[0, ...LAC, 1.62], [6, 960, 540, 0.86], [8, bx, by + 130, 2.5]], { duree: b < 8 ? 1.3 : 1.5, elan: b < 6 ? 0 : 0.012, dx: tremble * Math.sin(b * 47), dy: tremble * Math.cos(b * 39) });
    mots.forEach((m, i) => claque(m, b, 4 + i * 0.5, { dx: -1700 * part(b, 5.6 + i * 0.06, 6.1 + i * 0.06) ** 2 }));
    const v = vif(part(b, 8.6, 10.4));
    viser(c, ...ecran(entre(500, bx + 8, v), entre(1000, by + 26, v) - 60 * Math.sin(v * Math.PI)), b, [11.85], b < 7 ? 0 : 1);
  };
});

// ——— 12 à 18 : un clic, puis une ambiance par temps.
const AMBIANCES = [[14, "Éclat", ROSE], [15, "Doré", LILAS], [16, "Océan", SOLEIL], [17, "Cinéma", PRUNE]];
plan(12, 18, SOLEIL, (p) => {
  const fond = decor(p);
  const f = fenetre(p, ["lac-gris", "lac-auto", ...AMBIANCES.map((a) => `lac-${a[1]}`)]);
  const c = curseur(p);
  const un = legende(p, dit("Un clic.", "One click."), dit(500, 590), 900, PRUNE, "#fff", 170);
  const treize = legende(p, dit("13 ambiances.", "13 looks."), 560, 900, "#fff", PRUNE, 140);
  const onglet = milieu("lac-auto", "onglet");
  return (b) => {
    const n = AMBIANCES.findLastIndex((a) => b >= a[0]);
    fond(b, n < 0 ? SOLEIL : AMBIANCES[n][2]);
    const vues = ["lac-auto", ...AMBIANCES.map((a) => `lac-${a[1]}`)];
    const depuis = b - (n < 0 ? 12 : AMBIANCES[n][0]);
    f.montrer(vues[n + 1], n < 0 ? "lac-gris" : vues[n], 1500 * vif(part(depuis, 0, 0.6)), ...LAC);
    const secoue = 0.05 * choc(depuis, 11, 6);
    const ecran = cadrer(f, b, [[12, 960, 540, 0.86], [13.2, 1230, 470, 1.32]], { elan: 0.01, dy: 300 * secoue * (n < 0 ? 1 : 0.4) });
    promener(c, b, ecran, [[12, ...milieu("lac-gris", "auto")], [13.7, ...onglet], ...AMBIANCES.map(([a, nom]) => [a, ...milieu(`lac-${nom}`, "vignette")])]);
    un(b, 12.25, 13.4);
    treize(b, 14.5);
  };
});

// ——— 18 à 24 : le lac part en quatre quarts. Une tasse, son fond qui s'en va, un nouveau à chaque temps.
plan(18, 24, ROSE, (p) => {
  const fond = decor(p);
  const FONDS = [[20, "pastille", PRUNE], [21, "pastille", SOLEIL], [22, "pastille", ROSE], [23, "pastille", LILAS]];
  const f = fenetre(p, ["tasse", "tasse-0", "tasse-1", "tasse-2", "tasse-3", "tasse-4"]);
  const c = curseur(p);
  const ouste = legende(p, dit("Le fond ? Ouste.", "Background? Gone."), dit(500, 590), 955, PRUNE, "#fff", 110);
  const morceaux = [0, 1, 2, 3].map((i) => {
    const m = el(p, "div", { left: `${(i % 2) * 960}px`, top: `${(i >> 1) * 540}px`, width: "960px", height: "540px", overflow: "hidden", zIndex: 6, transformOrigin: `${(i % 2) * 100}% ${(i >> 1) * 100}%` });
    m.interieur = el(m, "div", { left: `${-(i % 2) * 960}px`, top: `${-(i >> 1) * 540}px`, width: "1920px", height: "1080px" });
    m.fond = decor(m.interieur);
    m.f = fenetre(m.interieur, ["lac-Cinéma"]);
    return m;
  });
  return (b) => {
    const n = FONDS.findLastIndex((x) => b >= x[0]);
    fond(b, n < 0 ? SOLEIL : FONDS[n][2]);
    if (n >= 0) f.montrer(`tasse-${n + 1}`, `tasse-${n}`, 1500 * vif(part(b, FONDS[n][0], FONDS[n][0] + 0.5)), ...LAC);
    else f.montrer(b < 19.4 ? "tasse" : "tasse-0", "tasse", b < 19.4 ? Infinity : 1500 * doux(part(b, 19.4, 19.95)), ...LAC);
    const ecran = cadrer(f, b, [[18, 960, 540, 0.86], [18.35, 1240, 520, 1.16]], { elan: 0.01 });
    promener(c, b, ecran, [[18, 1000, 900], [19.4, ...milieu("tasse", "enlever")], ...FONDS.map(([a], i) => [a, ...milieu(`tasse-${i + 1}`, "pastille")])]);
    ouste(b, 19.5);
    morceaux.forEach((m, i) => {
      const t = part(b, 18, 18.95);
      const e = t * t;
      const [sx, sy] = [i % 2 ? 1 : -1, i >> 1 ? 1 : -1];
      m.style.transform = `translate(${sx * 1200 * e}px,${sy * 800 * e}px) rotate(${sx * sy * 75 * e}deg)`;
      m.style.display = t < 1 ? "block" : "none";
      m.fond(17.99, PRUNE);
      m.f.montrer("lac-Cinéma");
      cadrer(m.f, 17.99, [[12, 960, 540, 0.86], [13.2, 1230, 470, 1.32]], { elan: 0.01 });
    });
  };
});

// ——— 24 à 28 : l'affiche. On écrit, on étire, et on plonge dedans.
plan(24, 28, SOLEIL, (p) => {
  const fond = decor(p);
  const lettres = Array.from({ length: 11 }, (_, i) => `titre-${String(i + 1).padStart(2, "0")}`);
  const tailles = Array.from({ length: 10 }, (_, i) => `grand-${i}`);
  const f = fenetre(p, [...lettres, ...tailles, "exporter"]);
  const c = curseur(p);
  const titre = legende(p, dit("Un titre.", "A headline."), 1430, 890, NUIT, "#fff", 170);
  return (b) => {
    fond(b, b < 26 ? SOLEIL : LILAS);
    const tire = part(b, 25.1, 26.1);
    const taille = Math.round(9 * borne(ressort(tire * 1.4, 6, 4.5), 0, 1));
    const nom = b < 25.05 ? lettres[borne(Math.floor((b - 24) * 11), 0, 10)] : b < 26.6 ? tailles[taille] : "exporter";
    f.montrer(nom);
    const ecran = cadrer(f, b, [[24, 789, 330, 1.35], [26.4, ...LAC, 1.62]], { duree: 0.7, elan: 0.01 });
    const { image, coin } = PLAN[`grand-${taille}`];
    const sort = part(b, 26.2, 26.8) ** 2;
    const [x, y] = ecran(image.x + coin.x * image.k, image.y + coin.y * image.k);
    const v = vif(part(b, 24.3, 25));
    viser(c, entre(1500, x, v) + 900 * sort, entre(1000, y, v) + 500 * sort, b, [25.05]);
    titre(b, 24.6, 26.4);
  };
});

// ——— 28 à 36 : une fenêtre, quatre, seize. Tout ce qu'il y a dedans.
plan(28, 36, NUIT, (p) => {
  const NOMS = ["exporter", "lac-Éclat", "tasse-0", "expert-menu", "recadrer", "tasse-1", "lac-auto", "accueil", "expert-photo", "peindre", "tasse-ouverte", "effets", "lac-Doré", "expert-palette", "tasse-2", "expert"];
  const ROTATION = ["effet", "lac-Océan", "recadrer", "tasse-3", "lac-Cinéma", "expert", "peindre", "lac-Éclat"];
  const mur = el(p, "div", { left: 0, top: 0, width: "1920px", height: "1080px", transformOrigin: "0 0" });
  const cases = NOMS.map((nom, i) => {
    const d = el(mur, "div", { left: `${(i % 4) * 480}px`, top: `${(i >> 2) * 270}px`, width: "480px", height: "270px" });
    d.f = fenetre(d, [...new Set([nom, ROTATION[i % 8]])]);
    return d;
  });
  const tout = legende(p, dit("Tout est dedans.", "It’s all in there."), 960, 540, SOLEIL, ENCRE, 190);
  return (b) => {
    p.style.background = b < 34.6 ? NUIT : "#fff";
    const crans = doux(part(b, 28.85, 29.15)) + doux(part(b, 29.85, 30.15));
    const z = 4 / 2 ** crans;
    mur.style.transform = `scale(${z})`;
    const pas = Math.floor(b * 2);
    cases.forEach((d, i) => {
      const [col, lig] = [i % 4, i >> 2];
      // Sur chaque demi-temps, trois fenêtres changent d'écran en sautant.
      const elue = b >= 30.5 && b < 34 && (i * 7 + pas * 5) % 16 < 3;
      const deja = b >= 30.5 && Math.floor(((Math.min(pas, 67) - 61) * 5 + i * 7) / 16) % 2 === 1;
      d.f.montrer(deja ? ROTATION[i % 8] : NOMS[i]);
      const k = (entre(1, 0.955, Math.min(crans, 1)) * (1 + (elue ? 0.1 * (1 - ((b * 2) % 1)) : 0))) / 4;
      d.f.style.transform = `translate(${240 - 960 * k}px,${135 - 540 * k}px) scale(${k})`;
      d.style.zIndex = elue ? 2 : 1;
      const t = Math.max(0, b - 34.6 - col * 0.12 - (3 - lig) * 0.07);
      d.style.transform = `translateY(${2300 * t * t}px) rotate(${(i % 2 ? 1 : -1) * 46 * t}deg)`;
    });
    tout(b, 32, 34.6);
  };
});

// ——— 36 à 44 : l'interrupteur « Expert » éteint la lumière et allume tout le reste.
plan(36, 44, "#fff", (p) => {
  const mots = [mot(p, dit("Et pour", "And for"), 230, ENCRE, 960, 330), mot(p, dit("les pros ?", "the pros?"), 230, ENCRE, 960, 560)];
  const inter = el(p, "div", { left: "760px", top: "760px", width: "400px", height: "210px", borderRadius: "105px" });
  const bouton = el(p, "div", { left: "785px", top: "785px", width: "160px", height: "160px", borderRadius: "50%", background: "#fff" });
  const c = curseur(p);
  const nuit = el(p, "div", { inset: 0, overflow: "hidden", zIndex: 6 });
  const fond = decor(nuit);
  const f = fenetre(nuit, ["expert", "expert-menu", "expert-photo"]);
  const mode = legende(nuit, dit("Mode Expert.", "Expert mode."), 700, 890, SOLEIL, ENCRE, 170);
  const menu = PLAN["expert-menu"].cibles.menu;
  return (b) => {
    mots.forEach((m, i) => claque(m, b, 36 + i, { dy: -60 * vif(part(b, 38, 38.4)) }));
    const s = ressort(b - 38, 9, 5);
    const allume = vif(part(b, 40, 40.3));
    pose(inter, { s: b < 38 ? 0 : s });
    inter.style.background = b < 40 ? "#C9B9CF" : SOLEIL;
    pose(bouton, { s: b < 38 ? 0 : s, x: 190 * allume });
    const v = vif(part(b, 38.4, 39.5));
    viser(c, entre(1700, 985, v), entre(1200, 885, v), b, [39.9], b >= 38.4 ? 1 : 0);
    nuit.style.clipPath = `circle(${2300 * doux(part(b, 40.05, 40.6))}px at 1055px 865px)`;
    nuit.style.display = b >= 40.05 ? "block" : "none";
    fond(b, NUIT);
    f.montrer(b < 41 ? "expert" : b < 42 ? "expert-menu" : b < 43 ? "expert-photo" : "expert");
    cadrer(f, b, [[40, 960, 540, 0.86], [41, menu.x + menu.w / 2 - 80, 380, 1.7], [42, 1700, 330, 2.1], [43, 960, 540, 0.86]], { duree: 0.4, elan: 0.04 });
    mode(b, 43);
  };
});

// ——— 44 à 54 : zéro ceci, zéro cela. Le O du logo fait le O.
const ZERO = { x: 1228, y: 372, r: 138 };
const TOURS = [[dit("compte.", "accounts."), PRUNE, "#fff"], [dit("pub.", "ads."), ROSE, ENCRE], [dit("abonnement.", "subscriptions."), SOLEIL, ENCRE], [dit("euro.", "cost."), LILAS, NUIT]];
plan(44, 54, PRUNE, (p) => {
  const zer = mot(p, dit("Zér", "Zer"), 430, "#fff", 1062, 340, 1);
  const fente = el(p, "div", { left: 0, top: "570px", width: "1920px", height: "400px", overflow: "hidden" });
  const mots = TOURS.map(([t, , c], i) => mot(fente, t, i === 2 ? dit(300, 240) : 370, c, 960, 190));
  return (b) => {
    const n = borne(Math.floor((b - 44) / 2), 0, 3);
    p.style.background = b < 52 ? TOURS[n][1] : SOLEIL;
    zer.style.color = TOURS[n][2];
    const file = part(b, 52, 52.6) ** 2;
    claque(zer, b, 44, { dy: -900 * file + 14 * choc(b - 44 - n * 2, 12, 6) });
    mots.forEach((m, i) => {
      // Comme un rouleau de machine à sous.
      const entree = i === 0 ? ressort(b - 44.5, 8, 5) : ressort(b - 44 - i * 2 + 0.12, 8, 5);
      const sortie = i === 3 ? file : vif(part(b, 45.88 + i * 2, 46.2 + i * 2));
      dire(m, { dy: 420 * (1 - entree) - 420 * sortie, o: b > 43.8 + i * 2 && sortie < 0.99 ? 1 : 0 });
    });
  };
});

// ——— 54 à 62 : le logo, et l'appli dessous.
const COIN = { cx: 960, cy: 300, cote: 380 };
plan(53.99, TEMPS + 1, SOLEIL, (p) => {
  const icone = el(p, "div", { left: 0, top: 0, width: "380px", height: "380px", transformOrigin: "190px 190px" }, {
    innerHTML: `<svg width="380" height="380" viewBox="0 0 64 64" style="overflow:visible"><rect width="64" height="64" rx="16" fill="${PRUNE}"/>${QUARTS.map((d) => `<path d="${d}" fill="#fff"/>`).join("")}</svg>`,
  });
  const quarts = [...icone.querySelectorAll("path")];
  const carre = icone.querySelector("rect");
  const f = fenetre(p, ["accueil", "lac-Éclat", "tasse-4", "exporter"]);
  const nom = mot(p, "OpenPics", 300, PRUNE, 0, 295, 0);
  const phrase = mot(p, dit("L’éditeur d’images gratuit. Pour de vrai.", "The free image editor. For real."), 84, ENCRE, 960, 545);
  const bouton = el(p, "div", { left: "660px", top: "632px", width: "600px", height: "134px", borderRadius: "67px 24px 67px 24px", background: PRUNE });
  const adresse = mot(p, dit("open.glsc.fr", "open.glsc.fr/en"), 78, "#fff", 960, 695);
  adresse.style.fontWeight = 700;
  return (b) => {
    nom.largeur ??= nom.offsetWidth;
    const cote = 300;
    const depart = (1920 - (cote + 50 + nom.largeur)) / 2;
    const range = doux(part(b, 55.4, 56));
    const k = entre(1, cote / 380, range);
    const cx = entre(COIN.cx, depart + cote / 2, range);
    pose(icone, { x: cx - 190, y: COIN.cy - 190, s: k });
    // Le carré pousse derrière le O, puis les quarts tournent chacun à leur tour pour devenir Pics.
    Object.assign(carre.style, { position: "static", transformOrigin: "32px 32px", transform: `scale(${ressort(b - 53.9, 9, 5)})` });
    VERS_O.forEach((angle, i) => {
      const e = b < 54.6 + i * 0.12 ? 0 : borne(ressort(b - 54.6 - i * 0.12, 8, 6), 0, 1.2);
      Object.assign(quarts[i].style, { position: "static", transformBox: "fill-box", transformOrigin: "center", transform: `rotate(${angle * (1 - e)}deg)` });
      if (i === 1) quarts[i].style.fill = b < 54.8 ? "#fff" : SOLEIL;
    });
    nom.x = depart + cote + 50;
    dire(nom, { o: b >= 55.8 ? 1 : 0 });
    nom.lettres.forEach((l, i) => {
      const t = b - 55.8 - i * 0.09;
      l.style.transform = t <= 0 ? "scale(0)" : `scale(${ressort(t, 9, 5)})`;
    });
    claque(phrase, b, 57);
    const s = ressort(b - 58, 9, 5);
    pose(bouton, { s: b < 58 ? 0 : s });
    dire(adresse, { k: b < 58 ? 0 : s, o: b < 58 ? 0 : 1 });
    f.montrer(["accueil", "lac-Éclat", "tasse-4", "exporter"][borne(Math.floor(b) - 57, 0, 3)]);
    f.style.transform = `translate(${(1920 * 0.28) / 2}px,${840 + 500 * (1 - borne(ressort(b - 57, 7, 5), 0, 2))}px) scale(.72)`;
    f.style.borderRadius = "26px";
  };
});

// ——— Par-dessus tout : le O qui balaie l'écran, se loge dans « Zéro », puis devient le logo.
plan(43.3, 54, "transparent", (p) => {
  p.style.zIndex = 50;
  const rideau = el(p, "div", { left: 0, top: 0, height: "1080px", background: PRUNE });
  const o = rondo(p);
  return (b) => {
    const t = part(b, 43.3, 44.05);
    const x = entre(-800, 2750, t);
    rideau.style.width = `${borne(x, 0, 1920)}px`;
    voir(rideau, t < 1);
    if (t < 1) return rouler(o, x, 540, 700, SOLEIL, { rot: 330 * t });
    const n = borne(Math.floor((b - 44) / 2), 0, 3);
    if (b < 52) {
      const arrive = ressort(b - 44.05, 7, 5);
      const d = b - 44 - n * 2;
      const saut = n ? 110 * 4 * part(d, 0, 0.5) * (1 - part(d, 0, 0.5)) : 0;
      return rouler(o, entre(2300, ZERO.x, arrive), ZERO.y - saut, ZERO.r, TOURS[n][2], { rot: -540 * (1 - arrive) + 90 * (n - 1 + vif(part(d, 0, 0.5))), ecrase: n ? 0.2 * choc(d - 0.5, 14, 8) : 0 });
    }
    const s = part(b, 52, 53.4);
    const r = entre(ZERO.r, 101, doux(s));
    rouler(o, entre(ZERO.x, COIN.cx, s), entre(ZERO.y, COIN.cy, s) - 160 * 4 * s * (1 - s), r, NUIT, { rot: 360 * s, ecrase: 0.24 * choc(b - 53.4, 13, 7) });
  };
});

window.seek = (image) => {
  const b = (image / IPS) * 2;
  for (const { a, z, e, image: dessine } of plans) {
    const visible = b >= a && b < z;
    e.style.display = visible ? "block" : "none";
    if (visible) dessine(b);
  }
};
window.IMAGES = (TEMPS / 2) * IPS;
window.__ready = (async () => {
  await Promise.all([700, 900].map((g) => document.fonts.load(`${g} 100px Onest`)));
  await Promise.all([...document.images].map((i) => i.decode()));
  window.seek(0);
})();
