"""Busca en memoria una función de UnrealScript por nombre (Clase.Funcion) y decodifica su bytecode de forma aproximada.

Uso: py -3 volcar-funcion.py <pid> <Clase.Funcion> [más funciones...]
Muestra: llamadas (finales/virtuales), variables usadas y constantes de texto, en orden.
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
for arg in sys.argv[2:]:
    nombres_buscados.update(arg.split('.'))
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


def es_objeto(p):
    if not (0x01000000 < p < 0x7f000000):
        return False
    c = u32(p + 0x34)
    return bool(c) and not fname(u32(c + 0x2c)).startswith('#')


def decodificar(bc):
    pasos = []
    k = 0
    while k < len(bc) - 1:
        op = bc[k]
        if op == 0x1F:  # constante de texto
            fin = bc.find(b'\0', k + 1)
            if fin > k:
                pasos.append(f'{k:04x} "{bc[k + 1:fin].decode("latin1")}"')
                k = fin + 1
                continue
        if op in (0x1C, 0x00, 0x01, 0x12, 0x35, 0x19, 0x20, 0x2E, 0x48, 0x10) and k + 5 <= len(bc):
            p = struct.unpack_from('<I', bc, k + 1)[0]
            if es_objeto(p):
                tipo = {0x1C: 'LLAMA', 0x00: 'local', 0x01: 'var', 0x12: 'ctx', 0x35: 'campo', 0x19: 'ctx', 0x20: 'obj',
                        0x2E: 'cast', 0x48: 'out', 0x10: 'arr'}[op]
                pasos.append(f'{k:04x} {tipo} {nombre_objeto(p)}')
                k += 5
                continue
        if op == 0x1B and k + 9 <= len(bc):
            i, n = struct.unpack_from('<II', bc, k + 1)
            if 0 < i < 400000 and n == 0 and not fname(i).startswith('#'):
                pasos.append(f'{k:04x} VIRTUAL {fname(i)}')
                k += 9
                continue
        if op == 0x21 and k + 9 <= len(bc):  # EX_NameConst
            i, n = struct.unpack_from('<II', bc, k + 1)
            if 0 < i < 400000 and n == 0 and not fname(i).startswith('#'):
                pasos.append(f"{k:04x} nombre '{fname(i)}'")
                k += 9
                continue
        k += 1
    return pasos


for arg in sys.argv[2:]:
    clase, func = arg.split('.')
    fi, ci = indice_de.get(func), indice_de.get(clase)
    if fi is None or ci is None:
        print(f'== {arg}: no encontré el nombre en la tabla')
        continue
    pat = struct.pack('<II', fi, 0)
    encontrado = False
    for base, d in regiones():
        i = d.find(pat)
        while i >= 0:
            obj = base + i - 0x2c
            if i >= 0x2c and u32(u32(obj + 0x28) + 0x2c) == ci and fname(u32(u32(obj + 0x34) + 0x2c)) == 'Function':
                # Script: TArray<BYTE> dentro del UStruct. Buscar {ptr, num, max} plausible entre +0x40 y +0x100.
                for off in range(0x40, 0x100, 4):
                    ptr, num, mx = struct.unpack('<III', leer(obj + off, 12) or bytes(12))
                    if 8 < num <= mx < 200000 and 0x01000000 < ptr < 0x7f000000:
                        bc = leer(ptr, num)
                        if bc and bc[-1] == 0x53:  # EX_EndOfScript
                            print(f'== {arg}  (objeto 0x{obj:08x}, script {num} bytes en +0x{off:x})')
                            for paso in decodificar(bc):
                                print('   ' + paso)
                            encontrado = True
                            break
                if encontrado:
                    break
            i = d.find(pat, i + 4)
        if encontrado:
            break
    if not encontrado:
        print(f'== {arg}: no encontré la función')
