"""Lista en qué clases existe una función de UnrealScript (por nombre). Uso: py -3 donde-funcion.py <pid> Nombre [Nombre...]"""
import sys, struct
args = sys.argv[2:]
sys.argv = [sys.argv[0], sys.argv[1]] + [f'X.{a}' for a in args]
exec(open(__file__.replace('donde-funcion.py', 'volcar-funcion.py'), encoding='utf-8').read().split('def decodificar')[0])
for func in args:
    fi = indice_de.get(func)
    if fi is None:
        print(func, ': sin nombre'); continue
    pat = struct.pack('<II', fi, 0)
    vistos = set()
    for base, d in regiones():
        i = d.find(pat)
        while i >= 0:
            obj = base + i - 0x2c
            if i >= 0x2c and i % 4 == 0 and fname(u32(u32(obj + 0x34) + 0x2c)) == 'Function':
                vistos.add(fname(u32(u32(obj + 0x28) + 0x2c)))
            i = d.find(pat, i + 4)
    print(func, ':', ', '.join(sorted(vistos)))
