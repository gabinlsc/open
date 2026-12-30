// Page Pics : le O qui se transforme en Pics, et la visite en images.
(function () {
  var signe = document.getElementById("signe");
  if (signe) {
    // Angles qui ramènent chaque quart de Pics à sa place dans le O.
    var VERS_O = [180, -180, -90, 90], quarts = signe.querySelectorAll("g"), soleil = quarts[1].firstChild, pics = false;
    var poser = function () {
      quarts.forEach(function (g, i) { g.style.transform = "rotate(" + (pics ? 0 : VERS_O[i]) + "deg)"; });
      soleil.style.fill = pics ? "" : "#FFFFFF";
    };
    signe.addEventListener("click", function () { pics = !pics; poser(); });
    if (!matchMedia("(prefers-reduced-motion: reduce)").matches) {
      poser();
      setTimeout(function () { if (!pics) { pics = true; poser(); } }, 900);
    } else pics = true;
  }

  // Sans JavaScript, toutes les captures s'affichent l'une sous l'autre ; avec, on en montre une à la fois.
  var liste = document.querySelector(".vues [role=tablist]");
  if (!liste) return;
  var onglets = [].slice.call(liste.children);
  function montrer(i, viser) {
    onglets.forEach(function (o, j) {
      o.setAttribute("aria-selected", String(i === j));
      o.tabIndex = i === j ? 0 : -1;
      var vue = document.getElementById(o.getAttribute("aria-controls"));
      vue.hidden = i !== j;
    });
    if (viser) onglets[i].focus({ preventScroll: true });
    var o = onglets[i];
    liste.scrollLeft = o.offsetLeft - (liste.clientWidth - o.offsetWidth) / 2;
  }
  liste.hidden = false;
  liste.addEventListener("click", function (e) {
    var i = onglets.indexOf(e.target.closest("[role=tab]"));
    if (i >= 0) montrer(i);
  });
  liste.addEventListener("keydown", function (e) {
    var i = onglets.indexOf(document.activeElement), n = onglets.length;
    if (e.key === "ArrowDown" || e.key === "ArrowRight") i = (i + 1) % n;
    else if (e.key === "ArrowUp" || e.key === "ArrowLeft") i = (i + n - 1) % n;
    else if (e.key === "Home") i = 0;
    else if (e.key === "End") i = n - 1;
    else return;
    e.preventDefault();
    montrer(i, true);
  });
  montrer(0);
})();
