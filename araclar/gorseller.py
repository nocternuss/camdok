"""Camdok'un logosunu, klasör simgesini ve duvar kâğıtlarını çizer.

Kullanım: python araclar/gorseller.py   (Pillow ve numpy gerekir)
"""
import hashlib
import json
from pathlib import Path

import numpy as np
from PIL import Image, ImageChops, ImageDraw, ImageFilter

KOK = Path(__file__).resolve().parent.parent
AYAR = KOK / "apps/settings"
S = 4  # kenarlar yumuşasın diye 4 kat büyük çizip küçültüyoruz


def dikey(boyut, ust, alt):
    w, h = boyut
    t = np.linspace(0, 1, h)[:, None, None]
    renk = np.array(ust) * (1 - t) + np.array(alt) * t
    return Image.fromarray(np.broadcast_to(renk, (h, w, 4)).astype("uint8"), "RGBA")


def kutu(boyut, alan, r):
    maske = Image.new("L", boyut, 0)
    ImageDraw.Draw(maske).rounded_rectangle(alan, r, fill=255)
    return maske


def bas(zemin, maske, dolgu):
    katman = Image.new("RGBA", zemin.size)
    katman.paste(dolgu, (0, 0), maske)
    zemin.alpha_composite(katman)


def logo(n=1024):
    N = n * S // 2
    b = (N, N)
    u = N / 1024
    im = Image.new("RGBA", b)
    govde = kutu(b, [48 * u, 48 * u, 976 * u, 976 * u], 216 * u)
    bas(im, govde, dikey(b, (52, 54, 61, 255), (8, 8, 10, 255)))
    # soldan vuran soğuk ışık
    isik = Image.new("L", b, 0)
    ImageDraw.Draw(isik).ellipse([-200 * u, 380 * u, 620 * u, 1150 * u], fill=120)
    isik = ImageChops.multiply(isik.filter(ImageFilter.GaussianBlur(130 * u)), govde)
    bas(im, isik, Image.new("RGBA", b, (108, 134, 190, 255)))
    # çentik
    centik = kutu(b, [322 * u, -80 * u, 702 * u, 236 * u], 84 * u)
    bas(im, ImageChops.multiply(centik, govde), Image.new("RGBA", b, (0, 0, 0, 255)))
    # cam çubuk ve simgeleri
    bas(im, kutu(b, [150 * u, 620 * u, 874 * u, 842 * u], 76 * u), dikey(b, (255, 255, 255, 88), (255, 255, 255, 40)))
    for i, a in enumerate((255, 205, 205)):
        x = (204 + i * 218) * u
        bas(im, kutu(b, [x, 662 * u, x + 180 * u, 800 * u], 44 * u), Image.new("RGBA", b, (255, 255, 255, a)))
    # ince kenar
    ic = kutu(b, [54 * u, 54 * u, 970 * u, 970 * u], 210 * u)
    bas(im, ImageChops.subtract(govde, ic), dikey(b, (255, 255, 255, 120), (255, 255, 255, 24)))
    return im.resize((n, n), Image.LANCZOS)


def klasor(n=256):
    N = n * S
    b = (N, N)
    u = N / 256
    im = Image.new("RGBA", b)
    arka = ImageChops.lighter(
        kutu(b, [22 * u, 48 * u, 122 * u, 120 * u], 16 * u),
        kutu(b, [22 * u, 66 * u, 234 * u, 206 * u], 18 * u),
    )
    bas(im, arka, dikey(b, (92, 96, 108, 255), (58, 61, 70, 255)))
    bas(im, kutu(b, [36 * u, 78 * u, 220 * u, 150 * u], 8 * u), Image.new("RGBA", b, (236, 238, 244, 255)))
    bas(im, kutu(b, [18 * u, 96 * u, 238 * u, 214 * u], 20 * u), dikey(b, (150, 156, 172, 255), (74, 78, 90, 255)))
    bas(im, kutu(b, [30 * u, 100 * u, 226 * u, 102.5 * u], 1 * u), Image.new("RGBA", b, (255, 255, 255, 120)))
    return im.resize((n, n), Image.LANCZOS)


# ad: zemin rengi, sonra (x, y, yarıçap, renk) ışıklar; oranlar ekran boyuna göre
DUVAR = [
    ((9, 10, 13), [(.18, .8, .5, (44, 62, 104)), (.86, .3, .36, (70, 76, 92))]),
    ((12, 12, 13), [(.5, 1.1, .6, (92, 94, 100))]),
    ((6, 6, 8), [(.78, .2, .42, (58, 60, 68)), (.1, .95, .4, (34, 36, 44))]),
    ((10, 12, 12), [(.25, .2, .5, (42, 66, 66)), (.9, .9, .45, (28, 44, 58))]),
    ((9, 8, 11), [(.8, .85, .5, (74, 52, 88)), (.2, .2, .4, (38, 40, 58))]),
    ((12, 9, 8), [(.75, .8, .5, (124, 66, 38)), (.15, .25, .4, (56, 40, 40))]),
    ((8, 11, 15), [(.5, .1, .5, (52, 88, 122)), (.5, 1.1, .4, (20, 32, 52))]),
    ((13, 11, 8), [(.2, .85, .5, (116, 92, 48)), (.85, .2, .35, (52, 46, 38))]),
    ((8, 12, 10), [(.7, .15, .5, (44, 96, 72)), (.2, .9, .45, (26, 52, 66))]),
    ((12, 8, 10), [(.3, .8, .5, (110, 44, 62)), (.85, .25, .4, (54, 40, 66))]),
    ((14, 15, 17), [(.5, .5, .7, (66, 70, 78))]),
    ((5, 6, 10), [(.85, .75, .55, (32, 48, 108)), (.3, .1, .35, (36, 40, 66))]),
]


def duvar(zemin, isiklar, w=2560, h=1440, tohum=0):
    y, x = np.mgrid[0:h, 0:w].astype("float32")
    resim = np.ones((h, w, 3), "float32") * np.array(zemin, "float32")
    for ox, oy, r, renk in isiklar:
        uzak = np.hypot(x - ox * w, y - oy * h) / (r * w)
        guc = np.exp(-(uzak**2) * 3.2)[..., None]
        resim += (np.array(renk, "float32") - resim) * guc
    # eğik cam şeritleri
    egik = (x * .82 + y * .57) / w
    for bas_, son, a in ((.34, .52, 7), (.55, .6, 5), (.86, 1.02, 6)):
        resim += (np.clip((egik - bas_) * w / 2, 0, 1) * np.clip((son - egik) * w / 2, 0, 1) * a)[..., None]
    # renk basamakları görünmesin diye hafif gren
    resim += np.random.default_rng(tohum).normal(0, .9, (h, w, 1)).astype("float32")
    return Image.fromarray(np.clip(resim, 0, 255).astype("uint8"))


def main():
    marka = KOK / "assets/brand"
    im = logo()
    im.save(marka / "camdok-1024.png", optimize=True)
    boylar = [(k, k) for k in (16, 20, 24, 32, 40, 48, 64, 128, 256)]
    for hedef in (marka / "camdok.ico", AYAR / "src-tauri/icons/icon.ico"):
        im.save(hedef, sizes=boylar)

    k = klasor()
    k.save(KOK / "assets/icons/folder.png", optimize=True)
    k.resize((96, 96), Image.LANCZOS).save(AYAR / "src/assets/icons/folder.webp", quality=90)

    liste, satir, giris = [], [], []
    for i, (zemin, isiklar) in enumerate(DUVAR, 1):
        ad = f"desktop-{i:02}.jpg"
        r = duvar(zemin, isiklar, tohum=i)
        r.save(AYAR / "wallpapers" / ad, quality=90, optimize=True)
        r.resize((400, 225), Image.LANCZOS).save(AYAR / "src/assets/wallpapers" / ad, quality=82, optimize=True)
        veri = (AYAR / "wallpapers" / ad).read_bytes()
        liste.append(dict(id=i, name=ad, source=ad, bytes=len(veri), sha256=hashlib.sha256(veri).hexdigest(), width=r.width, height=r.height))
        giris.append(f'import preview{i} from "./assets/wallpapers/{ad}";')
        satir.append(f"  {{ id: {i}, preview: preview{i}, width: 400, height: 225 }},")
    (AYAR / "wallpapers/catalog.json").write_text(json.dumps(liste, indent=2) + "\n", newline="\n")
    (AYAR / "src/wallpaper-catalog.ts").write_text(
        "// araclar/gorseller.py yazar.\n" + "\n".join(giris) + "\n\nexport const WALLPAPERS = [\n" + "\n".join(satir) + "\n] as const;\n",
        newline="\n", encoding="utf-8")
    print("duvar kâğıtları:", round(sum(d["bytes"] for d in liste) / 1e6, 1), "MB")


if __name__ == "__main__":
    main()
