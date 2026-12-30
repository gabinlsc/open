// Remplit la page de téléchargement depuis /pics/releases.json (déposé par le script de déploiement).
// Sans JavaScript ou sans ce fichier, la page garde son lien vers les versions publiées sur GitHub.
(function () {
  var liste = document.getElementById("downloads");
  if (!liste) return;
  // Le plus simple d'abord. Un type inconnu garde le libellé de releases.json.
  var TYPES = [
    [/\.exe$/i, "Installeur", "Le plus simple. S’installe pour vous seul, sans droits d’administrateur."],
    [/\.zip$/i, "Version portable", "Rien à installer : décompressez le dossier et lancez Pics."],
    [/\.msi$/i, "Installeur MSI", "Pour déployer Pics sur plusieurs ordinateurs."],
  ];
  function rang(f) { for (var i = 0; i < TYPES.length; i++) if (TYPES[i][0].test(f.name)) return i; return TYPES.length; }
  function mo(f) { return (f.size / 1048576).toFixed(1).replace(".", ",") + " Mo"; }
  function lien(f) { return "download/" + encodeURIComponent(f.name); }
  function el(nom, texte, classe) { var e = document.createElement(nom); if (texte) e.textContent = texte; if (classe) e.className = classe; return e; }

  fetch("releases.json", { cache: "no-cache" })
    .then(function (r) { if (!r.ok) throw new Error(r.status); return r.json(); })
    .then(function (d) {
      if (!d.files || !d.files.length) return;
      var files = d.files.slice().sort(function (a, b) { return rang(a) - rang(b); }), sums = document.getElementById("sums");
      liste.textContent = "";
      files.forEach(function (f, i) {
        var type = TYPES[rang(f)], li = el("li"), g = el("div"), a = el("a", "Télécharger", "btn");
        g.appendChild(el("h3", type ? type[1] : f.label));
        g.appendChild(el("span", (type ? type[2] + " " : "") + mo(f)));
        a.href = lien(f);
        a.setAttribute("aria-label", "Télécharger : " + (type ? type[1] : f.label));
        li.appendChild(g); li.appendChild(a); liste.appendChild(li);
        var s = el("li", f.name); s.appendChild(el("br")); s.appendChild(el("code", f.sha256)); sums.appendChild(s);
        if (i === 0 && rang(f) === 0) {
          document.getElementById("principal").href = lien(f);
          document.getElementById("principal-info").firstChild.textContent = "Version " + d.version + ", " + mo(f) + ", Windows 10 et 11. ";
        }
      });
      document.getElementById("sums-wrap").hidden = false;
    })
    .catch(function () { /* releases.json absent : le lien vers GitHub reste affiché */ });
})();
