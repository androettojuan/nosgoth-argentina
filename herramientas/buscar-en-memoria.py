"""Busca un texto (UTF-16 y ASCII) en toda la memoria de Nosgoth.exe y muestra el contexto.

Uso: py -3 buscar-en-memoria.py <pid> "<texto>" [bytes de contexto]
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
pid, texto = int(sys.argv[1]), sys.argv[2]
ctxb = int(sys.argv[3]) if len(sys.argv) > 3 else 400
h = k32.OpenProcess(0x0410, False, pid)
patrones = [('W', texto.encode('utf-16le')), ('A', texto.encode('latin1'))]
addr, vistos = 0, 0
while addr < 0x100000000:
    m = MBI()
    if not k32.VirtualQueryEx(h, ctypes.c_void_p(addr), ctypes.byref(m), ctypes.sizeof(m)):
        break
    base, size = m.BaseAddress or 0, m.RegionSize
    if m.State == 0x1000 and not (m.Protect & 0x100) and m.Protect not in (0x01,):
        buf = ctypes.create_string_buffer(size)
        r = ctypes.c_size_t()
        if k32.ReadProcessMemory(h, ctypes.c_void_p(base), buf, size, ctypes.byref(r)):
            data = buf.raw[:r.value]
            for tipo, pat in patrones:
                i = data.find(pat)
                while i >= 0 and vistos < 6:
                    vistos += 1
                    a = max(0, i - ctxb)
                    trozo = data[a:i + len(pat) + 200]
                    legible = trozo.decode('utf-16le', 'replace') if tipo == 'W' else trozo.decode('latin1')
                    legible = ''.join(c if c.isprintable() or c in '\n\r' else '·' for c in legible)
                    print(f'--- {tipo} en 0x{base + i:08x}\n{legible}\n')
                    i = data.find(pat, i + 1)
    addr = base + size
print('coincidencias:', vistos)
