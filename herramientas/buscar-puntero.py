"""Busca en toda la memoria del proceso un valor de 32 bits. Uso: py -3 buscar-puntero.py <pid> <valor hex> [...]"""
import ctypes, struct, sys
from ctypes import wintypes as wt
k32 = ctypes.WinDLL('kernel32', use_last_error=True)
k32.OpenProcess.restype = wt.HANDLE
k32.ReadProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
class MBI(ctypes.Structure):
    _fields_ = [('BaseAddress', ctypes.c_void_p), ('AllocationBase', ctypes.c_void_p), ('AllocationProtect', wt.DWORD),
                ('PartitionId', wt.WORD), ('RegionSize', ctypes.c_size_t), ('State', wt.DWORD), ('Protect', wt.DWORD), ('Type', wt.DWORD)]
k32.VirtualQueryEx.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.POINTER(MBI), ctypes.c_size_t]
h = k32.OpenProcess(0x0410, False, int(sys.argv[1]))
vals = [struct.pack('<I', int(v, 16)) for v in sys.argv[2:]]
addr = 0
while addr < 0x100000000:
    m = MBI()
    if not k32.VirtualQueryEx(h, ctypes.c_void_p(addr), ctypes.byref(m), ctypes.sizeof(m)): break
    base, size = m.BaseAddress or 0, m.RegionSize
    if m.State == 0x1000 and not (m.Protect & 0x100) and m.Protect != 1:
        b = ctypes.create_string_buffer(size); r = ctypes.c_size_t()
        if k32.ReadProcessMemory(h, ctypes.c_void_p(base), b, size, ctypes.byref(r)):
            d = b.raw[:r.value]
            for v in vals:
                i = d.find(v)
                while i >= 0:
                    if i % 4 == 0:
                        print(f'{v.hex()} en 0x{base+i:08x}  siguiente={d[i+4:i+8].hex()}  previo={d[i-8:i].hex()}')
                    i = d.find(v, i + 1)
    addr = base + size
