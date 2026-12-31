// Page introuvable : un clic remet le quart tombé, un autre le refait tomber.
(function () {
  var o = document.getElementById("piece");
  o.addEventListener("click", function () { o.setAttribute("aria-pressed", String(o.getAttribute("aria-pressed") !== "true")); });
})();
