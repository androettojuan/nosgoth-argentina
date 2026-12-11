"""Vuelca valores (texto, enteros) de todas las instancias de una clase de UnrealScript.

Uso: py -3 volcar-instancias.py <pid> <Clase> <Prop:desplazamiento_hex:tipo> ...   (tipo: s=texto, i=entero, b=byte, x=8 bytes hex)
Los desplazamientos salen de listar-propiedades.py.
"""
import sys, struct
pid, clase, props = sys.argv[1], sys.argv[2], [p.split(':') for p in sys.argv[3:]]
sys.argv = [sys.argv[0], pid, clase + '.X']
src = open(__file__.replace('volcar-instancias.py', 'volcar-funcion.py'), encoding='utf-8').read().split("for arg in sys.argv[2:]:\n    clase, func")[0]
_c = clase
exec(src)
clase = _c
ci = indice_de[clase]
cobj = None
for b0, d in regiones():
    i = d.find(struct.pack('<II', ci, 0))
    while i >= 0 and cobj is None:
        o = b0 + i - 0x2c
        try:
            if i >= 0x2c and fname(u32(u32(o + 0x34) + 0x2c)) == 'Class':
                cobj = o
        except Exception:
            pass
        i = d.find(struct.pack('<II', ci, 0), i + 4)
    if cobj:
        break

def texto(a):
    ptr, n = struct.unpack('<II', leer(a, 8) or bytes(8))
    if not ptr or not 0 < n < 2000:
        return ''
    return (leer(ptr, n * 2) or b'').decode('utf-16le', 'replace').rstrip('\0')

vistos = set()
for b0, d in regiones():
    i = d.find(struct.pack('<I', cobj))
    while i >= 0:
        if i >= 0x34 and (i - 0x34) % 4 == 0:
            o = b0 + i - 0x34
            try:
                n = nombre_objeto(o)
            except Exception:
                n = ''
            if o not in vistos and n and not n.startswith('#') and '.#' not in n:
                vistos.add(o)
                vals = []
                for nom, off, t in props:
                    a = o + int(off, 16)
                    if t == 's':
                        v = texto(a)
                    elif t == 'i':
                        v = struct.unpack('<i', leer(a, 4) or bytes(4))[0]
                    elif t == 'b':
                        v = (leer(a, 1) or b'\0')[0]
                    else:
                        v = (leer(a, 8) or b'').hex()
                    vals.append(f'{nom}={v!r}')
                print(f'{n}: ' + ' '.join(vals))
        i = d.find(struct.pack('<I', cobj), i + 4)
