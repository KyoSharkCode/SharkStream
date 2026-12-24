#!/usr/bin/env python3
"""Genera el icono de SharkStream (assets/icons/sharkstream.svg, .png y .ico) y el de su
plugin para Stream Deck (imgs/plugin.png y @2x).

Sigue el sistema de los iconos de la familia Shark (SharkCut, SharkPaint, SharkTools):
cuadro redondeado azul abisal, la aleta en bioluz y un borde que distingue cada
aplicación. El de SharkStream es coral, el rojo de «en directo», y a los lados de la
aleta salen dos ondas de emisión en lavanda.

A 16 y 24 px las ondas se empastan: esos tamaños llevan solo la aleta.

Uso: python3 tools/icono/generar_icono.py   (necesita Pillow)
"""

import math
import pathlib

from PIL import Image, ImageDraw

RAIZ = pathlib.Path(__file__).resolve().parents[2]
DESTINO = RAIZ / "assets" / "icons"
PLUGIN = RAIZ / "streamdeck" / "com.kyosumivt.sharkstream.sdPlugin" / "imgs"

ABISAL, BIOLUZ, LAVANDA, CORAL = "#0A1030", "#6FE3F0", "#BDB0E6", "#F25C7A"
ESCALA = 7.3  # rejilla de 24 × 24 dentro del cuadro de 256 px
ORIGEN = (40, 40)
GROSOR = 2.1

# La aleta de la familia, en la rejilla de 24 × 24.
ALETA_CURVAS = [
    ((3, 18), (7, 17), (10, 12), (12, 4)),
    ((12, 4), (13, 10), (16, 15), (21, 18)),
]
# Ondas de emisión: arcos centrados en la aleta, (radio, desde, hasta) en grados.
CENTRO_ONDAS = (12, 9)
ONDAS = [(6.8, 150, 210), (9.6, 145, 215)]


def bezier(p0, p1, p2, p3, pasos=48):
    puntos = []
    for i in range(pasos + 1):
        t = i / pasos
        u = 1 - t
        puntos.append(tuple(u**3 * a + 3 * u * u * t * b + 3 * u * t * t * c + t**3 * d
                            for a, b, c, d in zip(p0, p1, p2, p3)))
    return puntos


def arco(radio, desde, hasta, derecha, pasos=300):
    """Un arco de las ondas, a la izquierda de la aleta o, reflejado, a la derecha."""
    cx, cy = CENTRO_ONDAS
    puntos = []
    for i in range(pasos + 1):
        angulo = math.radians(desde + (hasta - desde) * i / pasos)
        x = cx + radio * math.cos(angulo)
        if derecha:
            x = 2 * cx - x
        puntos.append((x, cy + radio * math.sin(angulo)))
    return puntos


def dibujar(tam, ondas=True):
    """El icono a `tam` píxeles, dibujado a 4× y reducido."""
    k = 4
    lado = tam * k
    f = lado / 256
    imagen = Image.new("RGBA", (lado, lado), (0, 0, 0, 0))
    lienzo = ImageDraw.Draw(imagen)
    lienzo.rounded_rectangle([8 * f, 8 * f, 248 * f, 248 * f], radius=56 * f, fill=ABISAL,
                             outline=CORAL, width=max(1, round(10 * f)))

    def punto(x, y):
        return ((ORIGEN[0] + x * ESCALA) * f, (ORIGEN[1] + y * ESCALA) * f)

    radio = GROSOR * ESCALA * f / 2

    def estampar(trazo, color):
        # El trazo se estampa con círculos muy juntos: así las curvas quedan lisas.
        for x, y in (punto(*p) for p in trazo):
            lienzo.ellipse([x - radio, y - radio, x + radio, y + radio], fill=color)

    if ondas:
        for radio_onda, desde, hasta in ONDAS:
            for derecha in (False, True):
                estampar(arco(radio_onda, desde, hasta, derecha), LAVANDA)
    estampar([p for curva in ALETA_CURVAS for p in bezier(*curva, pasos=400)], BIOLUZ)
    return imagen.resize((tam, tam), Image.LANCZOS)


def svg():
    aleta = "M3 18c4-1 7-6 9-14 1 6 4 11 9 14"
    cx, cy = CENTRO_ONDAS

    def camino(radio, desde, hasta, derecha):
        def extremo(angulo):
            x = cx + radio * math.cos(math.radians(angulo))
            if derecha:
                x = 2 * cx - x
            return f"{x:.2f} {cy + radio * math.sin(math.radians(angulo)):.2f}"
        barrido = 0 if derecha else 1
        return f"M{extremo(desde)} A{radio} {radio} 0 0 {barrido} {extremo(hasta)}"

    ondas = "\n".join(
        f'    <path d="{camino(r, a, b, d)}" fill="none" stroke="{LAVANDA}" stroke-width="{GROSOR}" stroke-linecap="round"/>'
        for r, a, b in ONDAS for d in (False, True))
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">
  <rect x="8" y="8" width="240" height="240" rx="56" fill="{ABISAL}" stroke="{CORAL}" stroke-width="10"/>
  <g transform="translate({ORIGEN[0]} {ORIGEN[1]}) scale({ESCALA})">
{ondas}
    <path d="{aleta}" fill="none" stroke="{BIOLUZ}" stroke-width="{GROSOR}" stroke-linecap="round" stroke-linejoin="round"/>
  </g>
</svg>
"""


def main():
    DESTINO.mkdir(parents=True, exist_ok=True)
    (DESTINO / "sharkstream.svg").write_text(svg(), encoding="utf-8")
    dibujar(256).save(DESTINO / "sharkstream.png")
    tamanos = [16, 24, 32, 48, 64, 128, 256]
    capas = [dibujar(t, ondas=t >= 32) for t in tamanos]
    capas[-1].save(DESTINO / "sharkstream.ico", format="ICO", sizes=[(t, t) for t in tamanos],
                   append_images=capas[:-1])
    dibujar(256).save(PLUGIN / "plugin.png")
    dibujar(512).save(PLUGIN / "plugin@2x.png")


if __name__ == "__main__":
    main()
