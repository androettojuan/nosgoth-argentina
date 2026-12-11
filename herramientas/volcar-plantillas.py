"""Vuelca la caché de plantillas de ítems (ItemTemplateCache_K.Cache, TArray<OnlineInventoryItem>).
Uso: py -3 volcar-plantillas.py <pid> <dir. hex de los datos del array> <cantidad> > plantillas.tsv
Columnas: templateid, archetypeid, nombre, tipo, subtipo, clase, rareza, permanente, duración, descripción,
          nombre en inglés, descripción en inglés (de LocalizedNames / LocalizedDescriptions)"""
import sys, struct
pid, datos, cant = sys.argv[1], int(sys.argv[2], 16), int(sys.argv[3])
sys.argv = [sys.argv[0], pid, 'X.Y']
exec(open(__file__.replace('volcar-plantillas.py', 'volcar-funcion.py'), encoding='utf-8').read().split('def decodificar')[0])

def texto(a):
    p, n = u32(a), u32(a + 4)
    if not p or not (0 < n < 4000):
        return ''
    return (leer(p, n * 2) or b'').decode('utf-16le', 'replace').rstrip('\0').replace('\t', ' ').replace('\n', ' ').replace('\r', ' ')

def nombre(a):
    i = u32(a)
    return fname(i) if i else ''

paso = 0x100  # sizeof(OnlineInventoryItem) en este ejecutable
def localizado(a, idioma='en'):
    p, n = u32(a), u32(a + 4)
    for j in range(min(n, 16) if p else 0):
        q = p + j * 0x18  # struct { FString idioma; FString texto }
        if texto(q) == idioma:
            return texto(q + 0xc)
    return ''

RAREZAS = ['Common', 'Uncommon', 'Rare', 'Epic', 'Exotic', 'Mysterious']
for k in range(cant):
    e = datos + k * paso
    banderas = u32(e + 0x10)
    rz = (leer(e + 0x68, 1) or b'\0')[0]
    print('\t'.join(str(x) for x in (
        u32(e + 8), u32(e + 0xc), texto(e + 0x2c), nombre(e + 0x50), nombre(e + 0x58), nombre(e + 0x60),
        RAREZAS[rz] if rz < len(RAREZAS) else rz, 1 if banderas & 4 else 0, u32(e + 0x18), texto(e + 0x6c),
        localizado(e + 0x38), localizado(e + 0x44))))
