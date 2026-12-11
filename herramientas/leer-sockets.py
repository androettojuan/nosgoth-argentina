"""Muestra los sockets de Steam del proceso (gestor global en VA 0x1993fa0, exe sin ASLR). Uso: py -3 leer-sockets.py <pid>"""
import ctypes,sys,struct
from ctypes import wintypes as wt
k=ctypes.WinDLL('kernel32'); k.OpenProcess.restype=wt.HANDLE
k.ReadProcessMemory.argtypes=[wt.HANDLE,ctypes.c_void_p,ctypes.c_void_p,ctypes.c_size_t,ctypes.POINTER(ctypes.c_size_t)]
h=k.OpenProcess(0x10,False,int(sys.argv[1]))
def rd(a,n):
    b=ctypes.create_string_buffer(n); r=ctypes.c_size_t()
    return b.raw if k.ReadProcessMemory(h,a,b,n,ctypes.byref(r)) else b'\0'*n
u=lambda a: struct.unpack('<I',rd(a,4))[0]
m=u(0x1993fa0)
print('gestor',hex(m),'| red de usuario',hex(u(0x1993f58)),'| red GS',hex(u(0x1993f7c)))
for off in (0x4,0x10,0x1c):
    arr,n=u(m+off),u(m+off+4)
    print(' lista +%#x: %d' % (off,n))
    for i in range(min(n,10)):
        s=u(arr+i*4)
        if s: print('   obj',hex(s),'vt',hex(u(s)),rd(s+4,0x4c).hex())
