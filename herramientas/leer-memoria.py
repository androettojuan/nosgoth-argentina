"""Muestra bytes de la memoria de un proceso. Uso: py -3 leer-memoria.py <pid> <dir hex> [bytes]"""
import ctypes, sys
from ctypes import wintypes as wt
k32 = ctypes.WinDLL('kernel32', use_last_error=True)
k32.OpenProcess.restype = wt.HANDLE
k32.ReadProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
h = k32.OpenProcess(0x0410, False, int(sys.argv[1]))
a, n = int(sys.argv[2], 16), int(sys.argv[3]) if len(sys.argv) > 3 else 128
b = ctypes.create_string_buffer(n); r = ctypes.c_size_t()
k32.ReadProcessMemory(h, ctypes.c_void_p(a), b, n, ctypes.byref(r))
d = b.raw[:r.value]
for i in range(0, len(d), 16):
    ch = d[i:i+16]
    print(f'{a+i:08x}  {ch.hex(" "):48}  ' + ''.join(chr(c) if 32 <= c < 127 else '.' for c in ch))
