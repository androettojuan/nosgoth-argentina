"""Muestra la clase C++ (RTTI) del objeto apuntado por una global de NosgothServidor.exe (sin ASLR, base 0x400000).
Uso: py -3 rtti.py <pid> <VA hex de la global o del objeto> [obj]   (con 'obj' el valor ya es el objeto)"""
import ctypes,sys,struct
from ctypes import wintypes as wt
k=ctypes.WinDLL('kernel32'); k.OpenProcess.restype=wt.HANDLE
k.ReadProcessMemory.argtypes=[wt.HANDLE,ctypes.c_void_p,ctypes.c_void_p,ctypes.c_size_t,ctypes.POINTER(ctypes.c_size_t)]
h=k.OpenProcess(0x10,False,int(sys.argv[1]))
def rd(a,n):
    b=ctypes.create_string_buffer(n); r=ctypes.c_size_t()
    return b.raw if k.ReadProcessMemory(h,a,b,n,ctypes.byref(r)) else None
def u32(a):
    b=rd(a,4); return struct.unpack('<I',b)[0] if b else None
def nombre(obj):
    vt=u32(obj)
    if not vt: return '(sin vtable)'
    loc=u32(vt-4); td=u32(loc+12) if loc else None
    n=rd(td+8,96) if td else None
    return '%s vtable=%#x' % ((n.split(b'\0')[0].decode('latin1') if n else '?'), vt)
for a in sys.argv[2:]:
    if a=='obj': continue
    v=int(a,16); o=v if 'obj' in sys.argv else u32(v)
    print(a,'->',hex(o or 0), nombre(o) if o else '')
