// Le mur de carreaux de l'accueil : on tourne les quarts, quatre quarts bien placés referment un O.
// Même motif que `mur()` dans branding/generer.py (brand/mur.svg reste affiché sans JavaScript).
(function () {
  var mur = document.getElementById("mur");
  if (!mur) return;
  var FONDS = [["#3B1248", "#D3A6E3"], ["#FFC93C", "#5E2370"], ["#F1E4F6", "#5E2370"], ["#5E2370", "#FFFFFF"], ["#D3A6E3", "#3B1248"], ["#3B1248", "#FF8FA3"], ["#5E2370", "#FFC93C"]];
  var TOURS = [0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 0, 1, 0, 0, 0, 3, 0];
  var FERME = [180, 270, 90, 0]; // angle de chaque quart (haut gauche, haut droite, bas gauche, bas droite) quand le O est fermé
  var en = document.documentElement.lang === "en";
  var LIGNES = 4, calme = matchMedia("(prefers-reduced-motion: reduce)").matches;
  var n = 0, cases = [], angles = {}, actif = 0;

  function place(x, y) { return (y % 2) * 2 + (x % 2); }
  function pose(i) { cases[i].firstChild.style.transform = "rotate(" + angles[i % n + "," + Math.floor(i / n)] + "deg)"; }

  function construire() {
    var large = document.documentElement.clientWidth;
    var voulu = large < 600 ? 4 : large < 1000 ? 8 : 12;
    // Côté entier : les quarts voisins se touchent sans filet.
    mur.style.setProperty("--c", Math.ceil(large / voulu) + "px");
    if (voulu === n) return;
    var premier = n === 0;
    n = voulu;
    mur.style.setProperty("--n", n);
    mur.style.backgroundImage = "none";
    mur.textContent = "";
    cases = [];
    for (var i = 0; i < n * LIGNES; i++) {
      var x = i % n, y = Math.floor(i / n), c = FONDS[((x >> 1) * 5 + (y >> 1) * 3) % 7], cle = x + "," + y;
      if (!(cle in angles)) angles[cle] = FERME[place(x, y)] + 90 * TOURS[(x * 5 + y * 13 + x * y * 3) % 17];
      var b = document.createElement("button");
      b.type = "button";
      b.tabIndex = i === 0 ? 0 : -1;
      b.setAttribute("aria-label", (en ? "Rotate the tile, row " : "Tourner le carreau, ligne ") + (y + 1) + (en ? ", column " : ", colonne ") + (x + 1));
      b.style.background = c[0];
      b.innerHTML = '<svg viewBox="0 0 100 100" aria-hidden="true"><path d="M36 0H100A100 100 0 0 1 0 100V36A36 36 0 0 0 36 0Z" fill="' + c[1] + '"/></svg>';
      cases.push(b);
      mur.appendChild(b);
      if (premier && !calme && TOURS[(x * 5 + y * 13 + x * y * 3) % 17]) entrer(i, b.firstChild); else pose(i);
    }
    actif = 0;
  }

  // À l'arrivée, le mur n'est fait que de O, puis quelques carreaux tournent.
  function entrer(i, s) {
    s.style.transform = "rotate(" + FERME[place(i % n, Math.floor(i / n))] + "deg)";
    setTimeout(function () { if (cases[i] && cases[i].firstChild === s) pose(i); }, 500 + (i % n) * 70);
  }

  function tourner(i) {
    var x = i % n, y = Math.floor(i / n);
    angles[x + "," + y] += 90;
    pose(i);
    var x0 = x - (x % 2), y0 = y - (y % 2), bloc = [y0 * n + x0, y0 * n + x0 + 1, (y0 + 1) * n + x0, (y0 + 1) * n + x0 + 1];
    var ferme = bloc.every(function (j, k) { return angles[j % n + "," + Math.floor(j / n)] % 360 === FERME[k]; });
    if (!ferme) return;
    bloc.forEach(function (j, k) {
      var c = cases[j];
      c.style.transformOrigin = ["100% 100%", "0 100%", "100% 0", "0 0"][k];
      c.classList.remove("rond");
      void c.offsetWidth;
      c.classList.add("rond");
    });
  }

  mur.addEventListener("click", function (e) {
    var i = cases.indexOf(e.target.closest("button"));
    if (i < 0) return;
    cases[actif].tabIndex = -1; actif = i; cases[i].tabIndex = 0;
    tourner(i);
  });
  // Un seul arrêt de tabulation, puis les flèches.
  mur.addEventListener("keydown", function (e) {
    var i = actif, x = i % n;
    if (e.key === "ArrowRight" && x < n - 1) i++;
    else if (e.key === "ArrowLeft" && x > 0) i--;
    else if (e.key === "ArrowDown" && i + n < cases.length) i += n;
    else if (e.key === "ArrowUp" && i >= n) i -= n;
    else return;
    e.preventDefault();
    cases[actif].tabIndex = -1; cases[i].tabIndex = 0; actif = i;
    cases[i].focus({ preventScroll: true });
  });
  mur.setAttribute("role", "group");
  mur.setAttribute("aria-label", en ? "Wall of tiles to rotate. Arrow keys to move, Enter to rotate." : "Mur de carreaux à tourner. Flèches pour se déplacer, Entrée pour tourner.");
  construire();
  addEventListener("resize", construire);
})();
