// Page Vids : un petit banc de montage. La bande défile, un clic la coupe, le moniteur montre l'image sous la tête de lecture.
(function () {
  var banc = document.getElementById("banc"), moniteur = document.getElementById("moniteur");
  if (!banc || !moniteur) return;
  var calme = matchMedia("(prefers-reduced-motion: reduce)").matches;
  var DUREE = 18, FERME = [180, 270, 90, 0], NUIT = "#3B1248", PRUNE = "#5E2370", LILAS = "#D3A6E3", PALE = "#F1E4F6", SOLEIL = "#FFC93C";
  // Chaque plan : son début, sa fin (de 0 à 1), le fond, les quarts, et de combien chacun tourne d'une image à l'autre.
  var PLANS = [
    [0, 0.2, LILAS, NUIT, [1, 0, 0, 0]],
    [0.2, 0.34, PALE, PRUNE, [1, 1, 1, 1]],
    [0.34, 0.58, SOLEIL, PRUNE, [0, 1, -1, 0]],
    [0.58, 0.74, "#FFFFFF", PRUNE, [1, -1, -1, 1]],
    [0.74, 1, LILAS, PRUNE, [0, 0, 1, -1]],
  ];
  var TITRE = [0.05, 0.27], t = calme ? 0.12 : 0, largeur = 0, vignette = 0, coupes = [], vue = "";

  function image(p, i) {
    var s = "", angle = PLANS[p][4];
    for (var k = 0; k < 4; k++) s += '<g style="transform:translate(' + (k % 2 ? 101 : -1) + "px," + (k > 1 ? 101 : -1) + 'px) rotate(' + (FERME[k] + 90 * angle[k] * i) + 'deg)"><path d="M-14-50H50A100 100 0 0 1-50 50V-14A36 36 0 0 0-14-50Z" fill="' + PLANS[p][3] + '"/></g>';
    return '<svg viewBox="-153 -75 406 250" preserveAspectRatio="xMidYMid slice" aria-hidden="true"><rect x="-200" y="-200" width="600" height="600" fill="' + PLANS[p][2] + '"/>' + s + "</svg>";
  }
  function pistes() {
    banc.textContent = "";
    largeur = banc.clientWidth;
    vignette = largeur < 600 ? 92 : 128;
    var titre = document.createElement("span");
    titre.className = "titre";
    titre.style.left = TITRE[0] * 100 + "%";
    titre.style.width = (TITRE[1] - TITRE[0]) * 100 + "%";
    titre.textContent = moniteur.dataset.titre;
    var film = document.createElement("span"), son = document.createElement("span"), tete = document.createElement("span");
    film.className = "film-bande";
    son.className = "son";
    tete.className = "tete";
    var d = "";
    for (var x = 0, n = Math.floor(largeur / 7); x < n; x++) {
      var temps = (x / n) * 36, h = 5 + 20 * Math.exp(-3.2 * (temps % 1)) + 9 * Math.abs(Math.sin(x * 1.7) * Math.sin(x * 0.31));
      d += "M" + (x * 7 + 3.5) + " " + (22 - h / 1.7) + "v" + h / 0.85;
    }
    son.innerHTML = '<svg width="' + largeur + '" height="44" aria-hidden="true"><path d="' + d + '" stroke="' + LILAS + '" stroke-width="3" stroke-linecap="round"/></svg>';
    banc.append(titre, film, son, tete);
    monter();
  }
  /** Les morceaux du film. Un morceau montre sa part du plan : couper n'en décale aucune image. */
  function monter(neuve) {
    var film = banc.children[1];
    film.textContent = "";
    PLANS.forEach(function (plan, p) {
      var bords = [plan[0]].concat(coupes.filter(function (c) { return c > plan[0] && c < plan[1]; }), [plan[1]]);
      for (var i = 1; i < bords.length; i++) {
        var a = bords[i - 1], b = bords[i], m = document.createElement("span"), fond = document.createElement("span");
        m.className = "morceau" + (a === neuve ? " apres" : b === neuve ? " avant" : "");
        m.style.left = a * 100 + "%";
        m.style.width = (b - a) * 100 + "%";
        fond.style.left = (plan[0] - a) * largeur + "px";
        for (var k = 0; k * vignette < (plan[1] - plan[0]) * largeur; k++) fond.innerHTML += image(p, k);
        m.appendChild(fond);
        film.appendChild(m);
      }
    });
  }
  function montrer() {
    banc.lastChild.style.transform = "translateX(" + t * largeur + "px)";
    var p = PLANS.findIndex(function (x) { return t < x[1]; });
    var i = Math.floor(((t - PLANS[p][0]) * largeur) / vignette), nouvelle = p + "/" + i;
    if (nouvelle !== vue) {
      if (vue.split("/")[0] !== String(p)) moniteur.firstChild.innerHTML = image(p, i);
      else moniteur.querySelectorAll("g").forEach(function (g, k) { g.style.transform = "translate(" + (k % 2 ? 101 : -1) + "px," + (k > 1 ? 101 : -1) + "px) rotate(" + (FERME[k] + 90 * PLANS[p][4][k] * i) + "deg)"; });
      vue = nouvelle;
    }
    moniteur.classList.toggle("avec-titre", t >= TITRE[0] && t < TITRE[1]);
  }
  function couper(ou) {
    var proche = coupes.concat(PLANS.map(function (p) { return p[0]; }), [1]).some(function (c) { return Math.abs(c - ou) * largeur < 14; });
    if (proche) return;
    coupes.push(ou);
    coupes.sort(function (a, b) { return a - b; });
    monter(ou);
  }
  moniteur.innerHTML = "<span></span><b></b>";
  moniteur.lastChild.textContent = moniteur.dataset.titre;
  banc.hidden = moniteur.hidden = false;
  document.getElementById("banc-aide").hidden = false;
  pistes();
  montrer();
  // À la souris ou au doigt, on coupe là où on clique ; au clavier, à la tête de lecture.
  banc.addEventListener("click", function (e) {
    couper(e.detail === 0 ? t : (e.clientX - banc.getBoundingClientRect().left) / largeur);
  });
  addEventListener("resize", function () { if (banc.clientWidth !== largeur) { pistes(); vue = ""; montrer(); } });
  if (calme) return;
  var avant = 0, visible = true;
  new IntersectionObserver(function (e) { visible = e[0].isIntersecting; avant = 0; if (visible) requestAnimationFrame(pas); }).observe(banc);
  function pas(ms) {
    if (!visible) return;
    if (avant) t += Math.min(100, ms - avant) / 1000 / DUREE;
    avant = ms;
    if (t >= 1) { t = 0; if (coupes.length) { coupes = []; monter(); } }
    montrer();
    requestAnimationFrame(pas);
  }
})();
