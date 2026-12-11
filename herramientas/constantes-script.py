"""Extrae de la memoria de Nosgoth.exe las constantes de texto del bytecode de UnrealScript con prefijos tipados
(i32_, i64_, i16_, b_, s_, f_, d_, c_) y los nombres de operaciones cercanos.

Uso: py -3 constantes-script.py <pid> [regex de filtro de contexto]
"""
import ctypes
import os
import re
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
filtro = re.compile(sys.argv[2].encode()) if len(sys.argv) > 2 else None

# EX_StringConst (0x1F) + texto ASCII + NUL. Agrupamos las constantes que aparecen juntas (misma función).
patron = re.compile(rb'\x1f([A-Za-z0-9_ .,:/\-]{2,60})\x00')
addr = 0
grupos = []
while addr < 0x100000000:
    m = MBI()
    if not k32.VirtualQueryEx(h, ctypes.c_void_p(addr), ctypes.byref(m), ctypes.sizeof(m)):
        break
    base, size = m.BaseAddress or 0, m.RegionSize
    if m.State == 0x1000 and m.Type == 0x20000 and not (m.Protect & 0x100) and m.Protect != 1:  # MEM_PRIVATE (heap)
        b = ctypes.create_string_buffer(size)
        r = ctypes.c_size_t()
        if k32.ReadProcessMemory(h, ctypes.c_void_p(base), b, size, ctypes.byref(r)):
            d = b.raw[:r.value]
            actual, ultimo = [], -10**9
            for mm in patron.finditer(d):
                if mm.start() - ultimo > 600 and actual:
                    grupos.append(actual)
                    actual = []
                actual.append(mm.group(1).decode())
                ultimo = mm.start()
            if actual:
                grupos.append(actual)
    addr = base + size

vistos = set()
for g in grupos:
    if not os.environ.get('TODO') and not any(re.match(r'^(i16|i32|i64|b|s|f|d|c|dto)_', x) for x in g):
        continue
    clave = tuple(g)
    if clave in vistos:
        continue
    vistos.add(clave)
    texto = ' | '.join(g)
    if filtro and not filtro.search(texto.encode()):
        continue
    print(texto[:700])
