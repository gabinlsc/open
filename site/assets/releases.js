// Remplit la page de téléchargement d'un module depuis son releases.json (déposé par le script de déploiement).
// La liste dit de quel module il s'agit : <ul id="downloads" data-module="vids">. Sans rien : Pics.
// Sans JavaScript ou sans ce fichier, la page reste comme elle est écrite : un lien vers GitHub pour Pics,
// « bientôt » pour un module encore jamais publié.
(function () {
  var liste = document.getElementById("downloads");
  if (!liste) return;
  var en = document.documentElement.lang === "en";
  var module = liste.getAttribute("data-module") || "pics";
  var nom = module.charAt(0).toUpperCase() + module.slice(1);
  // Les fichiers sont dans le dossier du module, d'où que vienne la page.
  var base = new URL("../" + module + "/", document.currentScript.src).href;
  // Le plus simple d'abord. Un type inconnu garde le libellé de releases.json.
  var TYPES = en ? [
    [/\.msi$/i, "Installer", "The easiest way. For every account on the computer."],
    [/\.zip$/i, "Portable version", "Nothing to install: unzip the folder and start " + nom + "."],
    [/\.exe$/i, "Installer without admin rights", "For your account only."],
  ] : [
    [/\.msi$/i, "Installeur", "Le plus simple. Pour tous les comptes de l’ordinateur."],
    [/\.zip$/i, "Version portable", "Rien à installer : décompressez le dossier et lancez " + nom + "."],
    [/\.exe$/i, "Installeur sans droits d’administrateur", "Pour votre compte seulement."],
  ];
  function rang(f) { for (var i = 0; i < TYPES.length; i++) if (TYPES[i][0].test(f.name)) return i; return TYPES.length; }
  function mo(f) { var n = (f.size / 1048576).toFixed(1); return en ? n + " MB" : n.replace(".", ",") + " Mo"; }
  function lien(f) { return base + "download/" + encodeURIComponent(f.name); }
  function el(nom, texte, classe) { var e = document.createElement(nom); if (texte) e.textContent = texte; if (classe) e.className = classe; return e; }

  fetch(base + "releases.json", { cache: "no-cache" })
    .then(function (r) { if (!r.ok) throw new Error(r.status); return r.json(); })
    .then(function (d) {
      if (!d.files || !d.files.length) return;
      var files = d.files.slice().sort(function (a, b) { return rang(a) - rang(b); }), sums = document.getElementById("sums");
      liste.textContent = "";
      files.forEach(function (f, i) {
        var type = TYPES[rang(f)], li = el("li"), g = el("div"), a = el("a", en ? "Download" : "Télécharger", "btn");
        g.appendChild(el("h3", type ? type[1] : f.label));
        g.appendChild(el("span", (type ? type[2] + " " : "") + mo(f)));
        a.href = lien(f);
        a.setAttribute("aria-label", (en ? "Download: " : "Télécharger : ") + (type ? type[1] : f.label));
        li.appendChild(g); li.appendChild(a); liste.appendChild(li);
        var s = el("li", f.name); s.appendChild(el("br")); s.appendChild(el("code", f.sha256)); sums.appendChild(s);
        if (i === 0 && rang(f) === 0) {
          document.getElementById("principal").href = lien(f);
          document.getElementById("principal-info").firstChild.textContent = "Version " + d.version + ", " + mo(f) + (en ? ", Windows 10 and 11. " : ", Windows 10 et 11. ");
        }
      });
      document.getElementById("sums-wrap").hidden = false;
      // Vids : rien à télécharger avant la première version, la page l'annonce seulement.
      document.querySelectorAll("[data-avant]").forEach(function (e) { e.hidden = true; });
      document.querySelectorAll("[data-publie]").forEach(function (e) { e.hidden = false; });
    })
    .catch(function () { /* releases.json absent : la page reste comme elle est écrite */ });
})();
