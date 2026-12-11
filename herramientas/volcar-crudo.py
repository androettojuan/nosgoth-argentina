"""Vuelca bytes crudos de una función de script y resuelve punteros a objetos y nombres.
Uso: py -3 volcar-crudo.py <pid> Clase.Funcion"""
import sys, struct
pid, objetivo = sys.argv[1], sys.argv[2]
clase, func = objetivo.split('.')
src = open(__file__.replace('volcar-crudo.py', 'volcar-funcion.py'), encoding='utf-8').read().split("for arg in sys.argv[2:]:\n    clase, func")[0]
exec(src)
fi, ci = indice_de[func], indice_de[clase]
pat = struct.pack('<II', fi, 0)
for b0, d in regiones():
    i = d.find(pat)
    while i >= 0:
        o = b0 + i - 0x2c
        if i >= 0x2c and u32(u32(o + 0x28) + 0x2c) == ci and fname(u32(u32(o + 0x34) + 0x2c)) == 'Function':
            ptr, num = struct.unpack('<II', leer(o + 0x54, 8))
            bc = leer(ptr, num)
            for k in range(0, len(bc), 16):
                ch = bc[k:k + 16]
                print(f'{k:04x} {ch.hex(" "):48} ' + ''.join(chr(c) if 32 <= c < 127 else '.' for c in ch))
            for k in range(len(bc) - 4):
                p = struct.unpack_from('<I', bc, k)[0]
                if es_objeto(p):
                    n = nombre_objeto(p)
                    if not n.startswith('#') and not n.startswith('None'):
                        print(f'  @{k:04x} -> {n}')
            for k in range(len(bc) - 8):
                a, b = struct.unpack_from('<II', bc, k)
                if 0 < a < 400000 and b == 0 and not fname(a).startswith('#') and len(fname(a)) > 3:
                    print(f'  nombre @{k:04x} = {fname(a)}')
            sys.exit()
        i = d.find(pat, i + 4)
print('no encontrada')
