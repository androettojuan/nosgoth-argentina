"""Lista las funciones de script cuyo bytecode llama (0x1C + puntero) a la función dada.
Uso: py -3 referencias.py <pid> Clase.Funcion"""
import sys, struct
pid, objetivo = sys.argv[1], sys.argv[2]
clase, func = objetivo.split('.')
src = open(__file__.replace('referencias.py', 'volcar-funcion.py'), encoding='utf-8').read().split("for arg in sys.argv[2:]:\n    clase, func")[0]
exec(src)
fi, ci = indice_de[func], indice_de[clase]
fobj = None
for b0, d in regiones():
    i = d.find(struct.pack('<II', fi, 0))
    while i >= 0:
        o = b0 + i - 0x2c
        if i >= 0x2c and u32(u32(o + 0x28) + 0x2c) == ci and fname(u32(u32(o + 0x34) + 0x2c)) .endswith(('Function','Property')):
            fobj = o
            break
        i = d.find(struct.pack('<II', fi, 0), i + 4)
    if fobj:
        break
print(f'{objetivo} en 0x{fobj:08x}')
llam = b'' + struct.pack('<I', fobj)
hits = []
for b0, d in regiones():
    i = d.find(llam)
    while i >= 0:
        hits.append(b0 + i)
        i = d.find(llam, i + 1)
# funciones dueñas: buscar UFunction cuyo Script (ptr,num en +0x54) contenga cada llamada
for b0, d in regiones():
    for k in range(0x54, len(d) - 8, 4):
        ptr, num = struct.unpack_from('<II', d, k)
        if num == 0 or num > 0x20000:
            continue
        for t in hits:
            if ptr <= t < ptr + num:
                obj = b0 + k - 0x54
                try:
                    if fname(u32(u32(obj + 0x34) + 0x2c)) in ('Function', 'State'):
                        print(f'  llamada desde {nombre_objeto(obj)} (+0x{t - ptr:x})')
                except Exception:
                    pass
