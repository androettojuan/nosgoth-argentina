"""Arma un mapa nombre -> dirección (RVA) de las funciones nativas de UnrealScript en Nosgoth.exe.

En UE3 cada clase registra pares {const char* nombre, puntero a función} ("UClaseexecFuncion").
Uso: py -3 mapear-nativas.py <exe> <salida.json>
"""
import json
import re
import struct
import sys

exe = open(sys.argv[1], 'rb').read()
pe = struct.unpack_from('<I', exe, 0x3C)[0]
n = struct.unpack_from('<H', exe, pe + 6)[0]
opt = struct.unpack_from('<H', exe, pe + 20)[0]
base = struct.unpack_from('<I', exe, pe + 52)[0]
secs = []
for k in range(n):
    o = pe + 24 + opt + k * 40
    secs.append((exe[o:o + 8].rstrip(b'\0'),) + struct.unpack_from('<IIII', exe, o + 8))


def fva(fo):
    for _, vs, v, rs, raw in secs:
        if raw <= fo < raw + rs:
            return base + v + fo - raw


def off(va):
    r = va - base
    for _, vs, v, rs, raw in secs:
        if v <= r < v + max(vs, rs):
            return r - v + raw


text = [s for s in secs if s[0] == b'.text'][0]
tlo, thi = base + text[2], base + text[2] + text[1]
nombres = {}
for m in re.finditer(rb'[A-Z][A-Za-z0-9_]*exec[A-Za-z0-9_]+\x00', exe):
    nombres[fva(m.start())] = m.group()[:-1].decode()
# Buscar en todo el archivo punteros a esos nombres seguidos de un puntero a .text
mapa = {}
for i in range(0, len(exe) - 8, 4):
    p = struct.unpack_from('<I', exe, i)[0]
    if p in nombres:
        f = struct.unpack_from('<I', exe, i + 4)[0]
        if tlo <= f < thi:
            mapa[nombres[p]] = f - base
json.dump(mapa, open(sys.argv[2], 'w'), indent=0, sort_keys=True)
print(len(nombres), 'nombres,', len(mapa), 'con dirección')
for k in sorted(mapa):
    if 'OnlineSuite' in k or 'Phosphorous' in k or 'Gaia' in k:
        print(k, hex(mapa[k]))
