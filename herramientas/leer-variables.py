"""Lee en vivo propiedades de las instancias de una clase de UnrealScript.

Uso: py -3 leer-variables.py <pid> <Clase> <Prop1> [Prop2 ...]
Busca el UProperty de cada propiedad, deduce su desplazamiento y muestra el valor en cada instancia.
"""
import ctypes
import re
import struct
import sys
from ctypes import wintypes as wt

k32 = ctypes.WinDLL('kernel32', use_last_error=True)
k32.OpenProcess.restype = wt.HANDLE
k32.ReadProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]


class MBI(ctypes.Structure):
    _fields_ = [('BaseAddress', ctypes.c_void_p), ('AllocationBase', ctypes.c_void_p), ('AllocationProtect', wt.DWORD),
                ('PartitionId', wt.WORD), ('RegionSize', ctypes.c_size_t), ('State', wt.DWORD), ('Protect', wt.DWORD), ('Type', wt.DWORD)]


k32.VirtualQueryEx.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.POINTER(MBI), ctypes.c_size_t]
h = k32.OpenProcess(0x0410, False, int(sys.argv[1]))


def leer(a, n):
    b = ctypes.create_string_buffer(n)
    r = ctypes.c_size_t()
    if a and k32.ReadProcessMemory(h, ctypes.c_void_p(a), b, n, ctypes.byref(r)) and r.value:
        return b.raw[:r.value]
    return None


def u32(a):
    b = leer(a, 4)
    return struct.unpack('<I', b)[0] if b and len(b) == 4 else 0


def regiones():
    addr = 0
    while addr < 0x100000000:
        m = MBI()
        if not k32.VirtualQueryEx(h, ctypes.c_void_p(addr), ctypes.byref(m), ctypes.sizeof(m)):
            return
        base, size = m.BaseAddress or 0, m.RegionSize
        if m.State == 0x1000 and not (m.Protect & 0x100) and m.Protect != 1:
            d = leer(base, size)
            if d:
                yield base, d
        addr = base + size


# --- tabla de nombres
e0 = None
for base, d in regiones():
    i = d.find(b'None\x00')
    while i >= 0:
        if i >= 0x10 and d[i + 0x15:i + 0x15 + 13] == b'ByteProperty\x00':
            e0 = base + i - 0x10
            break
        i = d.find(b'None\x00', i + 1)
    if e0:
        break
patron = struct.pack('<II', e0, e0 + 0x15)
GN = None
for base, d in regiones():
    i = d.find(patron)
    if i >= 0 and i % 4 == 0:
        GN = base + i
        break
cache = {}


def fname(i):
    if i in cache:
        return cache[i]
    if i > 400000:
        return f'#{i}'
    p = u32(GN + 4 * i)
    t = (leer(p + 0x10, 128) or b'').split(b'\0')[0] if p else b''
    r = t.decode() if t and all(32 <= c < 127 for c in t) else f'#{i}'
    cache[i] = r
    return r


indice_de = {}
bloque = b''
for pag in range(0, 4 * 400000, 0x1000):
    t = leer(GN + pag, 0x1000)
    if not t:
        break
    bloque += t
nombres_buscados = set()
nombres_buscados.update(sys.argv[2:])
nombres_buscados.update(['Class', 'Function'])
for k in range(0, len(bloque), 4):
    p = struct.unpack_from('<I', bloque, k)[0]
    if not p:
        continue
    t = (leer(p + 0x10, 80) or b'').split(b'\0')[0]
    try:
        s = t.decode()
    except Exception:
        continue
    if s in nombres_buscados:
        indice_de[s] = k // 4


def nombre_objeto(o):
    if not o:
        return 'null'
    n = fname(u32(o + 0x2c))
    outer = u32(o + 0x28)
    return (fname(u32(outer + 0x2c)) + '.' + n) if outer else n



clase, props = sys.argv[2], sys.argv[3:]
ci = indice_de.get(clase)
if ci is None:
    sys.exit('no encontré el nombre de la clase')
# 1) el objeto UClass: objeto con nombre = clase y cuya clase se llame "Class"
clase_obj = None
pat = struct.pack('<II', ci, 0)
for b0, d in regiones():
    i = d.find(pat)
    while i >= 0:
        o = b0 + i - 0x2c
        if i >= 0x2c and fname(u32(u32(o + 0x34) + 0x2c)) == 'Class':
            clase_obj = o
            break
        i = d.find(pat, i + 4)
    if clase_obj:
        break
print(f'clase {clase} en 0x{clase_obj:08x}')
# 2) cada UProperty: objeto con nombre = prop y Outer = la clase (o una clase base); buscar desplazamiento plausible
desp = {}
for prop in props:
    pi = indice_de.get(prop)
    if pi is None:
        print(f'  {prop}: nombre desconocido')
        continue
    pat = struct.pack('<II', pi, 0)
    for b0, d in regiones():
        i = d.find(pat)
        hecho = False
        while i >= 0:
            o = b0 + i - 0x2c
            tipo = fname(u32(u32(o + 0x34) + 0x2c)) if i >= 0x2c else ''
            if tipo.endswith('Property') and (u32(o + 0x28) == clase_obj or prop not in desp):
                cab = leer(o, 0x80) or b''
                desp[prop] = (o, tipo, cab, nombre_objeto(u32(o + 0x28)))
                if u32(o + 0x28) == clase_obj:
                    hecho = True
                    break
            i = d.find(pat, i + 4)
        if hecho:
            break
for prop, (o, tipo, cab, outer) in desp.items():
    print(f'  {prop}: {tipo} de {outer}  cabecera: ' + ' '.join(f'{struct.unpack_from("<I", cab, k)[0]:x}' for k in range(0x3c, 0x80, 4)))
# 3) instancias: objetos cuya clase es clase_obj
inst = []
patc = struct.pack('<I', clase_obj)
for b0, d in regiones():
    i = d.find(patc)
    while i >= 0:
        if i >= 0x34 and (i - 0x34) % 4 == 0:
            o = b0 + i - 0x34
            if fname(u32(o + 0x2c)) .startswith(clase) or True:
                n = nombre_objeto(o)
                if clase in n or n.startswith('Default__'):
                    inst.append(o)
        i = d.find(patc, i + 4)
print('instancias:', [f'0x{o:08x} {nombre_objeto(o)}' for o in inst[:10]])

for o in inst[:6]:
    print(f'-- 0x{o:08x} {nombre_objeto(o)}')
    for prop, (po, tipo, cab, outer) in desp.items():
        off = struct.unpack_from('<I', cab, 0x60)[0]
        tam = struct.unpack_from('<I', cab, 0x44)[0]
        raw = leer(o + off, max(4, min(tam, 16))) or b''
        if tipo == 'ObjectProperty' or tipo == 'ClassProperty' or tipo == 'ComponentProperty':
            v = struct.unpack_from('<I', raw, 0)[0]
            print(f'     {prop} (+0x{off:x}) = {nombre_objeto(v) if v else "None"}')
        elif tipo == 'BoolProperty':
            mask = struct.unpack_from('<I', cab, 0x6c)[0] or 1
            print(f'     {prop} (+0x{off:x}) = {bool(struct.unpack_from("<I", raw, 0)[0] & mask)} (raw {raw[:4].hex()})')
        else:
            print(f'     {prop} (+0x{off:x}) [{tipo}] = {raw.hex(" ")}')
