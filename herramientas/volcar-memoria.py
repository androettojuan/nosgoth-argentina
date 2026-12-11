"""Vuelca toda la memoria legible de un proceso a un archivo (para buscar claves u objetos fuera de línea).

Uso: py -3 volcar-memoria.py <pid> <salida.bin> [solo_imagen]
Escribe <salida.bin> (regiones pegadas) y <salida.bin>.idx (base, tamaño, tipo por línea).
Con solo_imagen=1 vuelca sólo las regiones del ejecutable (MEM_IMAGE).
"""
import ctypes
import sys
from ctypes import wintypes as wt

k32 = ctypes.WinDLL('kernel32', use_last_error=True)
k32.OpenProcess.restype = wt.HANDLE
k32.ReadProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]


class MBI(ctypes.Structure):
    _fields_ = [('BaseAddress', ctypes.c_void_p), ('AllocationBase', ctypes.c_void_p), ('AllocationProtect', wt.DWORD),
                ('PartitionId', wt.WORD), ('RegionSize', ctypes.c_size_t), ('State', wt.DWORD), ('Protect', wt.DWORD), ('Type', wt.DWORD)]


k32.VirtualQueryEx.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.POINTER(MBI), ctypes.c_size_t]
pid, salida = int(sys.argv[1]), sys.argv[2]
solo_imagen = len(sys.argv) > 3 and sys.argv[3] == '1'
h = k32.OpenProcess(0x0410, False, pid)
if not h:
    sys.exit('No pude abrir el proceso %d' % pid)
addr, total = 0, 0
with open(salida, 'wb') as out, open(salida + '.idx', 'w') as idx:
    while addr < 0x100000000:
        m = MBI()
        if not k32.VirtualQueryEx(h, ctypes.c_void_p(addr), ctypes.byref(m), ctypes.sizeof(m)):
            break
        base, size = m.BaseAddress or 0, m.RegionSize
        legible = m.State == 0x1000 and not (m.Protect & 0x100) and m.Protect not in (0x01,)
        if legible and (not solo_imagen or m.Type == 0x1000000):
            buf = ctypes.create_string_buffer(size)
            r = ctypes.c_size_t()
            if k32.ReadProcessMemory(h, ctypes.c_void_p(base), buf, size, ctypes.byref(r)) and r.value:
                out.write(buf.raw[:r.value])
                idx.write('%x %x %x\n' % (base, r.value, m.Type))
                total += r.value
        addr = base + size
print('volcados %.1f MB' % (total / 1e6))
