// Le menu Solutions s'ouvre sans JavaScript (c'est un <details>). Ici : il se referme d'un clic ailleurs, avec Échap, ou quand on en sort au clavier.
(function () {
  var menu = document.querySelector(".solutions");
  if (!menu) return;
  document.addEventListener("click", function (e) { if (!menu.contains(e.target)) menu.open = false; });
  menu.addEventListener("focusout", function (e) { if (e.relatedTarget && !menu.contains(e.relatedTarget)) menu.open = false; });
  document.addEventListener("keydown", function (e) {
    if (e.key !== "Escape" || !menu.open) return;
    menu.open = false;
    menu.firstElementChild.focus();
  });
})();
