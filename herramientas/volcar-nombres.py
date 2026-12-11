"""Vuelca toda la tabla de nombres de Unreal (GNames) de Nosgoth.exe a un archivo de texto.

Uso: py -3 volcar-nombres.py <pid> <salida.txt>
"""
import ctypes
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
gnames = None
for base, d in regiones():
    i = d.find(patron)
    if i >= 0 and i % 4 == 0:
        gnames = base + i
        break
print(f'GNames en 0x{gnames:08x}')
nombres = []
bloque = b''
for pag in range(0, 4 * 400000, 0x1000):
    trozo = leer(gnames + pag, 0x1000)
    if not trozo:
        break
    bloque += trozo
for k in range(0, len(bloque), 4):
    p = struct.unpack_from('<I', bloque, k)[0]
    if p == 0:
        nombres.append('')
        continue
    t = (leer(p + 0x10, 128) or b'').split(b'\0')[0]
    if not t or not all(32 <= c < 127 for c in t):
        if len(nombres) > 1000 and all(x == '' for x in nombres[-50:]):
            break
        nombres.append('')
        continue
    nombres.append(t.decode())
with open(sys.argv[2], 'w', encoding='utf-8') as f:
    for k, n in enumerate(nombres):
        if n:
            f.write(f'{k}\t{n}\n')
print(len([n for n in nombres if n]), 'nombres')
