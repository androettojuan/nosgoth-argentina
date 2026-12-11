"""Muestra la dirección (RVA) de la función nativa de funciones 'native' de UnrealScript.
Uso: py -3 nativa-de.py <pid> Clase.Funcion [...]"""
import sys, struct, re, subprocess, ctypes
from ctypes import wintypes as wt
pid = sys.argv[1]
out = subprocess.run([sys.executable, __file__.replace('nativa-de.py', 'volcar-funcion.py'), pid] + sys.argv[2:], capture_output=True, text=True, encoding='utf-8', errors='replace').stdout
k = ctypes.WinDLL('kernel32'); k.OpenProcess.restype = wt.HANDLE
k.ReadProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
h = k.OpenProcess(0x410, False, int(pid))
ps = ctypes.WinDLL('psapi'); mods = (wt.HMODULE * 4)(); n = wt.DWORD()
ps.EnumProcessModules(h, mods, ctypes.sizeof(mods), ctypes.byref(n)); base = mods[0]
for m in re.finditer(r'== (\S+)\s+\(objeto (0x[0-9a-f]+)', out):
    b = ctypes.create_string_buffer(4); r = ctypes.c_size_t()
    k.ReadProcessMemory(h, int(m.group(2), 16) + 0xa0, b, 4, ctypes.byref(r))
    v = struct.unpack('<I', b.raw)[0]
    print(m.group(1), hex(v - base) if v else '(sin nativa)')
