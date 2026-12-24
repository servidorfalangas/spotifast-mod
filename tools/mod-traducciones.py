#!/usr/bin/env python3
"""Pone las traducciones del mod en los catálogos de otra versión de Spotifast.

    mod-traducciones.py BASE MOD DESTINO

BASE es el catálogo de la versión sobre la que se hizo el mod, MOD el del mod
y DESTINO el de la versión que se va a compilar, que se reescribe. Pasan los
textos que el mod tradujo de otra forma y los que añadió. No se mezclan como
código porque cada versión de Spotifast cambia las líneas de casi todos.
"""
import re
import sys


def entradas(texto):
    """Cada entrada del catálogo con su clave: el contexto y el original."""
    for bloque in re.split(r"\n\s*\n", texto.strip("\n")):
        partes, campo = {}, None
        for linea in bloque.splitlines():
            if linea.startswith("#"):
                continue
            nuevo = re.match(r'(msg\w+(?:\[\d+\])?)\s+(".*")\s*$', linea)
            if nuevo:
                campo = nuevo[1]
                partes[campo] = nuevo[2][1:-1]
            elif campo and linea.startswith('"'):
                partes[campo] += linea.strip()[1:-1]
        clave = (partes.get("msgctxt"), partes.get("msgid"))
        traducido = {k: v for k, v in partes.items() if k.startswith("msgstr")}
        yield clave, traducido, bloque


def poner(base, mod, destino):
    antes = {clave: traducido for clave, traducido, _ in entradas(base)}
    del_mod = {}
    for clave, traducido, bloque in entradas(mod):
        if clave[1] and antes.get(clave) != traducido:
            del_mod[clave] = bloque
    salida, puestas = [], 0
    for clave, _, bloque in entradas(destino):
        suyo = del_mod.pop(clave, None)
        if suyo is not None:
            # Los comentarios y las líneas de origen son los de la versión nueva.
            notas = [l for l in bloque.splitlines() if l.startswith("#")]
            texto = [l for l in suyo.splitlines() if not l.startswith("#")]
            bloque = "\n".join(notas + texto)
            puestas += 1
        salida.append(bloque)
    # Los que cambiaron de texto en Spotifast ya no hacen falta; los que
    # añadió el mod van al final.
    nuevas = [bloque for clave, bloque in del_mod.items() if clave not in antes]
    return "\n\n".join(salida + nuevas) + "\n", puestas, len(nuevas)


def main():
    base, mod, destino = sys.argv[1:]
    leer = lambda ruta: open(ruta, encoding="utf-8").read()
    texto, puestas, nuevas = poner(leer(base), leer(mod), leer(destino))
    with open(destino, "w", encoding="utf-8", newline="\n") as archivo:
        archivo.write(texto)
    print(f"{destino}: {puestas} cambiadas, {nuevas} añadidas")


if __name__ == "__main__":
    main()
