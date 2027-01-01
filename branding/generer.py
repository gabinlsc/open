"""Génère toute l'identité d'Open à partir d'une seule géométrie : quatre quarts d'anneau.

Usage : pip install fonttools brotli resvg_py pillow && python3 branding/generer.py
Écrit les logos et images du site, les icônes des modules et les visuels de leurs installeurs Windows.
"""
import io
import struct
from pathlib import Path

import resvg_py
from fontTools.misc.transform import Transform
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
from PIL import Image

RACINE = Path(__file__).resolve().parent.parent
SITE = RACINE / "site/assets/brand"

PRUNE, NUIT, PALE, LILAS, SOLEIL, ROSE, ENCRE = "#5E2370", "#3B1248", "#F1E4F6", "#D3A6E3", "#FFC93C", "#FF8FA3", "#220A2B"
BLANC = "#FFFFFF"

# Un module = une position des quatre quarts (haut gauche, haut droite, bas gauche, bas droite).
# Chaque valeur est le coin de la case où se trouve le centre de l'arc : b/t = bas/haut, l/r = gauche/droite.
MODULES = {
    "open": (("br", "bl", "tr", "tl"), None),
    "pics": (("tl", "tr", "br", "bl"), 1),  # le quart jaune est le soleil, les deux du bas la colline
    "vids": (("bl", "bl", "tl", "tl"), 3),  # une avance rapide ; le jaune en bas à droite la distingue de Pics en 16 px
}


def n(v):
    return f"{v:.2f}".rstrip("0").rstrip(".")


def quart(x, y, coin, cote, creux, couleur):
    """Quart d'anneau dans la case (x, y) de côté `cote`, centré sur `coin`, trou de rayon `creux`."""
    cx, sx = (x, 1) if coin[1] == "l" else (x + cote, -1)
    cy, sy = (y, 1) if coin[0] == "t" else (y + cote, -1)
    sens = 1 if sx * sy > 0 else 0
    return (
        f'<path d="M{n(cx + sx * creux)} {n(cy)}H{n(cx + sx * cote)}A{n(cote)} {n(cote)} 0 0 {sens} {n(cx)} {n(cy + sy * cote)}'
        f'V{n(cy + sy * creux)}A{n(creux)} {n(creux)} 0 0 {1 - sens} {n(cx + sx * creux)} {n(cy)}Z" fill="{couleur}"/>'
    )


def dessin(module, couleur, accent, cote=16.2, joint=1.6, creux=6.2):
    coins, chaud = MODULES[module]
    d = 32 - cote - joint / 2
    return "".join(
        quart(d + (i % 2) * (cote + joint), d + (i // 2) * (cote + joint), c, cote, creux, accent if i == chaud else couleur)
        for i, c in enumerate(coins)
    )


def carre(module, inverse=False, rx=16, **geo):
    """Le carré arrondi et son dessin, dans une boîte de 64."""
    fond, trait = (BLANC, PRUNE) if inverse else (PRUNE, BLANC)
    accent = "#F0B100" if inverse else SOLEIL
    return f'<rect width="64" height="64" rx="{rx}" fill="{fond}"/>' + dessin(module, trait, accent, **geo)


def svg(contenu, w=64, h=64, titre=None):
    t = f' role="img" aria-label="{titre}"><title>{titre}</title>' if titre else ">"
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {n(w)} {n(h)}" width="{n(w)}" height="{n(h)}"{t}{contenu}</svg>\n'


_polices = {}


def texte(mot, x, y, corps, couleur, graisse=800, serre=-0.045):
    """Texte en Onest converti en tracés (aucune police requise pour l'afficher). Renvoie (svg, x de fin)."""
    if graisse not in _polices:
        f = TTFont(RACINE / "site/assets/fonts/onest.woff2")
        _polices[graisse] = instantiateVariableFont(f, {"wght": graisse})
    f = _polices[graisse]
    glyphes, table, k = f.getGlyphSet(), f.getBestCmap(), corps / f["head"].unitsPerEm
    pen = SVGPathPen(glyphes, ntos=n)
    for c in mot:
        g = table[ord(c)]
        glyphes[g].draw(TransformPen(pen, Transform(k, 0, 0, -k, x, y)))
        x += glyphes[g].width * k + serre * corps
    return f'<path d="{pen.getCommands()}" fill="{couleur}"/>', x - serre * corps


def logo(module, sombre=False):
    """Carré + nom, aux mêmes proportions que le logo de StudioGLSC."""
    encre, second = (BLANC, LILAS) if sombre else (ENCRE, PRUNE)
    corps, base = 36.5, 45.2
    s, x = texte("Open", 81.5, base, corps, encre)
    if module != "open":
        t, x = texte(module.capitalize(), x - 0.045 * corps, base, corps, second)
        s += t
    nom = "Open" if module == "open" else "Open" + module.capitalize()
    return svg(carre(module) + s, x + 2, 64, nom)


def png(source, w, h=None):
    return Image.open(io.BytesIO(bytes(resvg_py.svg_to_bytes(svg_string=source, width=w, height=h or w)))).convert("RGBA")


# Jusqu'à 64 px, les joints seraient flous : dessin plus grand, joints calés sur les pixels.
PETITES = {16: (5, 2, 1.6), 20: (6, 2, 2), 24: (7, 2, 2.6), 32: (10, 2, 3.4), 40: (12, 2, 4.4), 48: (13, 2, 5), 64: (17, 2, 6.4)}


def icone(module, taille):
    if taille in PETITES:
        cote, joint, creux = (v * 64 / taille for v in PETITES[taille])
        return png(svg(carre(module, cote=cote, joint=joint, creux=creux)), taille)
    return png(svg(carre(module)), taille)


def ico(chemin, module, tailles):
    """ICO écrit à la main : Pillow redimensionnerait la grande image au lieu de garder nos petits dessins."""
    images = []
    for t in tailles:
        b = io.BytesIO()
        icone(module, t).save(b, "PNG", optimize=True)
        images.append((t, b.getvalue()))
    pos, tete, corps = 6 + 16 * len(images), struct.pack("<HHH", 0, 1, len(images)), b""
    for t, d in images:
        tete += struct.pack("<BBBBHHII", t % 256, t % 256, 0, 0, 1, 32, len(d), pos + len(corps))
        corps += d
    chemin.write_bytes(tete + corps)


COINS = ("br", "bl", "tr", "tl")
TOURNE = {"br": "bl", "bl": "tl", "tl": "tr", "tr": "br"}
FONDS = [(NUIT, LILAS), (SOLEIL, PRUNE), (PALE, PRUNE), (PRUNE, BLANC), (LILAS, NUIT), (NUIT, ROSE), (PRUNE, SOLEIL)]
TOURS = [0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 0, 1, 0, 0, 0, 3, 0]


def mur(x0, y0, colonnes, lignes, cote, decalage=0):
    """Le mur de carreaux. Même règle que site/assets/mur.js."""
    s = ""
    for y in range(lignes):
        for x in range(colonnes):
            u = x + decalage
            fond, piece = FONDS[((u >> 1) * 5 + (y >> 1) * 3) % 7]
            coin = COINS[(y % 2) * 2 + u % 2]
            for _ in range(TOURS[(u * 5 + y * 13 + u * y * 3) % 17]):
                coin = TOURNE[coin]
            px, py = x0 + x * cote, y0 + y * cote
            s += f'<path d="M{n(px)} {n(py)}h{n(cote)}v{n(cote)}h-{n(cote)}z" fill="{fond}"/>' + quart(px, py, coin, cote, cote * 0.36, piece)
    return s


def partage(chemin, module, lignes):
    """Image de partage 1200 × 630 : logo, titre, mur de carreaux."""
    s = f'<rect width="1200" height="630" fill="{PRUNE}"/><g transform="translate(64 56)">{carre(module, inverse=True)}</g>'
    s += texte("Open" if module == "open" else "Open" + module.capitalize(), 146, 102, 38, BLANC)[0]
    for i, ligne in enumerate(lignes):
        s += texte(ligne, 60, 232 + i * 84, 88, BLANC)[0]
    s += mur(0, 390, 10, 2, 120)
    png(svg(s, 1200, 630), 1200, 630).convert("RGB").save(chemin, optimize=True)


def bmp(chemin, contenu, w, h):
    """BMP 24 bits, le seul format accepté par NSIS et WiX."""
    chemin.parent.mkdir(parents=True, exist_ok=True)
    png(svg(contenu, w, h), w, h).convert("RGB").save(chemin, "BMP")


def application(m):
    """Un module : interface, icône de l'application, installeurs."""
    ui, app, nom = RACINE / m / "ui/public", RACINE / m / "crates/app", "Open" + m.capitalize()
    icones, inst = app / "icons", app / "installer"
    for d in (ui, icones, inst):
        d.mkdir(parents=True, exist_ok=True)
    (ui / "favicon.svg").write_text(svg(carre(m), titre=nom))
    (ui / f"{m}-blanc.svg").write_text(svg(carre(m, inverse=True), titre=nom))
    for fichier, t in (("32x32", 32), ("128x128", 128), ("128x128@2x", 256)):
        icone(m, t).save(icones / f"{fichier}.png", optimize=True)
    ico(icones / "icon.ico", m, (16, 20, 24, 32, 40, 48, 64, 128, 256))
    marque = lambda x, y, t: f'<g transform="translate({x} {y}) scale({t / 64})">{carre(m)}</g>'
    blanc = lambda w, h: f'<rect width="{w}" height="{h}" fill="{BLANC}"/>'
    bmp(inst / "nsis-entete.bmp", blanc(150, 57) + marque(97, 6, 45), 150, 57)
    cote = f'<rect width="164" height="314" fill="{PRUNE}"/><g transform="translate(22 26) scale(.75)">{carre(m, inverse=True)}</g>'
    cote += texte(nom, 21, 108, 28, BLANC)[0] + mur(0, 150, 4, 4, 41)
    bmp(inst / "nsis-cote.bmp", cote, 164, 314)
    bmp(inst / "msi-bandeau.bmp", blanc(493, 58) + marque(438, 7, 44), 493, 58)
    bmp(inst / "msi-fond.bmp", blanc(493, 312) + cote, 493, 312)


def main():
    for m in MODULES:
        nom = "Open" if m == "open" else "Open" + m.capitalize()
        (SITE / f"{m}-logo.svg").write_text(logo(m))
        (SITE / f"{m}-logo-fond-sombre.svg").write_text(logo(m, sombre=True))
        (SITE / f"{m}-icone.svg").write_text(svg(carre(m), titre=nom))
        (SITE / f"{m}-icone-blanc.svg").write_text(svg(carre(m, inverse=True), titre=nom))
        ico(SITE / f"{m}.ico", m, (16, 32, 48))
        # iOS arrondit lui-même : fond plein, sans coins.
        png(svg(carre(m, rx=0)), 180).convert("RGB").save(SITE / f"{m}-180.png", optimize=True)
    (SITE / "open.ico").replace(RACINE / "site/favicon.ico")
    (SITE / "mur.svg").write_text(svg(mur(0, 0, 14, 6, 100), 1400, 600))
    partage(SITE / "open-partage.png", "open", ["Des outils créatifs", "libres et gratuits."])
    partage(SITE / "pics-partage.png", "pics", ["L’éditeur d’images", "libre et gratuit."])
    partage(SITE / "open-partage-en.png", "open", ["Free, open source", "creative tools."])
    partage(SITE / "pics-partage-en.png", "pics", ["The free, open source", "image editor."])

    partage(SITE / "vids-partage.png", "vids", ["L’éditeur vidéo", "libre et gratuit."])
    partage(SITE / "vids-partage-en.png", "vids", ["The free, open source", "video editor."])
    for m in MODULES:
        if m != "open":
            application(m)

    # Microsoft Store : icônes du paquet, puis images de la fiche.
    store = RACINE / "pics/crates/app/store/images"
    store.mkdir(parents=True, exist_ok=True)
    for nom, base in (("Square44x44Logo", 44), ("StoreLogo", 50)):
        for echelle in (100, 125, 150, 200, 400):
            icone("pics", round(base * echelle / 100 + 0.01)).save(store / f"{nom}.scale-{echelle}.png", optimize=True)
    for echelle in (100, 125, 150, 200, 400):
        png(svg(carre("pics", rx=0)), round(1.5 * echelle + 0.01)).save(store / f"Square150x150Logo.scale-{echelle}.png", optimize=True)
    # Sans ces noms-là, Windows pose l'icône sur un carré de couleur dans la barre des tâches.
    for t in (16, 20, 24, 32, 48, 256):
        for suite in ("", "_altform-unplated", "_altform-lightunplated"):
            icone("pics", t).save(store / f"Square44x44Logo.targetsize-{t}{suite}.png", optimize=True)
    fiche = store.parent / "fiche"
    fiche.mkdir(parents=True, exist_ok=True)
    grand = lambda x, y, t: f'<g transform="translate({x} {y}) scale({t / 64})">{carre("pics", inverse=True)}</g>'
    carree = f'<rect width="1080" height="1080" fill="{PRUNE}"/>' + grand(90, 90, 300) + texte("OpenPics", 84, 620, 210, BLANC)[0] + mur(0, 756, 7, 3, 162)
    png(svg(carree, 1080, 1080), 1080, 1080).convert("RGB").save(fiche / "carre-1080x1080.png", optimize=True)
    haute = f'<rect width="720" height="1080" fill="{PRUNE}"/>' + grand(60, 70, 220) + texte("OpenPics", 56, 470, 142, BLANC)[0] + mur(0, 600, 5, 4, 144)
    png(svg(haute, 720, 1080), 720, 1080).convert("RGB").save(fiche / "affiche-720x1080.png", optimize=True)
    print("identité générée")


if __name__ == "__main__":
    main()
