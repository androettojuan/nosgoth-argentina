"""Muestra el socket del beacon anfitrión del servidor. Uso: py -3 leer-beacon.py <pid> <dir. hex del MPObject_K>"""
import ctypes,sys,struct
from ctypes import wintypes as wt
k=ctypes.WinDLL('kernel32'); k.OpenProcess.restype=wt.HANDLE
k.ReadProcessMemory.argtypes=[wt.HANDLE,ctypes.c_void_p,ctypes.c_void_p,ctypes.c_size_t,ctypes.POINTER(ctypes.c_size_t)]
h=k.OpenProcess(0x10,False,int(sys.argv[1]))
def rd(a,n):
    b=ctypes.create_string_buffer(n); r=ctypes.c_size_t()
    return b.raw if k.ReadProcessMemory(h,a,b,n,ctypes.byref(r)) else b'\0'*n
u=lambda a: struct.unpack('<I',rd(a,4))[0]
mp=int(sys.argv[2],16); hb=u(mp+0x68); print('HostBeacon',hex(hb),'vtable',hex(u(hb)))
print('puerto +0x70 =',u(hb+0x70),' backlog +0x11c =',u(hb+0x11c))
s=u(hb+0x40); print('Socket',hex(s),'vtable',hex(u(s)) if s else None)
if s:
    print('socket bytes',rd(s,32).hex())
    vt=u(s); print('vt entradas',[hex(u(vt+i*4)) for i in range(12)])
