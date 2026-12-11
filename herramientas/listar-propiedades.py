"""Lista las propiedades (nombre, tipo, desplazamiento) de clases o structs de UnrealScript en un juego en ejecución.

Uso: py -3 listar-propiedades.py <pid> <Clase1> [Clase2 ...]
"""
import sys, struct
pid, clases = sys.argv[1], sys.argv[2:]
sys.argv = [sys.argv[0], pid] + [c + '.X' for c in clases]
src = open(__file__.replace('listar-propiedades.py', 'volcar-funcion.py'), encoding='utf-8').read().split("for arg in sys.argv[2:]:\n    clase, func")[0]
exec(src)
objs = {}
for c in clases:
    ci = indice_de.get(c)
    if ci is None:
        print(f'== {c}: nombre desconocido'); continue
    pat = struct.pack('<II', ci, 0)
    for b0, d in regiones():
        i = d.find(pat)
        while i >= 0:
            o = b0 + i - 0x2c
            try:
                t = fname(u32(u32(o + 0x34) + 0x2c)) if i >= 0x2c else ''
            except Exception:
                t = ''
            if t in ('Class', 'ScriptStruct'):
                objs[o] = c
            i = d.find(pat, i + 4)
res = {o: [] for o in objs}
for b0, d in regiones():
    for o, c in objs.items():
        pat = struct.pack('<I', o)
        i = d.find(pat)
        while i >= 0:
            if i >= 0x28 and (i - 0x28) % 4 == 0:
                p = b0 + i - 0x28
                try:
                    t = fname(u32(u32(p + 0x34) + 0x2c))
                except Exception:
                    t = ''
                if t.endswith('Property'):
                    cab = leer(p, 0x80) or bytes(0x80)
                    extra = []
                    for k in (0x70, 0x74, 0x78):
                        q = struct.unpack_from('<I', cab, k)[0]
                        if q and es_objeto(q):
                            n = nombre_objeto(q)
                            if not n.startswith('#') and not n.startswith('None'):
                                extra.append(n)
                    res[o].append((struct.unpack_from('<I', cab, 0x60)[0], fname(u32(p + 0x2c)), t, ' '.join(extra)))
            i = d.find(pat, i + 4)
for o, c in objs.items():
    print(f'== {c} (0x{o:08x})')
    for off, n, t, e in sorted(set(res[o])):
        print(f'   +0x{off:03x} {n}: {t} {e}')
