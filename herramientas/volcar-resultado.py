"""Vuelca las filas (mapa clave→valor) de un ServiceOperationResult_K vivo.
Uso: py -3 volcar-resultado.py <pid> <dir. hex de la instancia> [...]"""
import ctypes,sys,struct
from ctypes import wintypes as wt
k=ctypes.WinDLL('kernel32'); k.OpenProcess.restype=wt.HANDLE
k.ReadProcessMemory.argtypes=[wt.HANDLE,ctypes.c_void_p,ctypes.c_void_p,ctypes.c_size_t,ctypes.POINTER(ctypes.c_size_t)]
h=k.OpenProcess(0x410,False,int(sys.argv[1]))
def rd(a,n):
    b=ctypes.create_string_buffer(n); r=ctypes.c_size_t()
    return b.raw if k.ReadProcessMemory(h,a,b,n,ctypes.byref(r)) else b'\0'*n
u=lambda a: struct.unpack('<I',rd(a,4))[0]
def fstr(a):
    p,n=u(a),u(a+4)
    return rd(p,min(n,200)*2).decode('utf-16le','replace').rstrip('\0') if p and 0<n<5000 else ''
for a in sys.argv[2:]:
    o=int(a,16); filas,nf,act=u(o+0x3c),u(o+0x40),u(o+0x48)
    print(a,'filas',nf,'actual',act)
    for f in range(min(nf,3)):
        fila=filas+f*60; datos,n=u(fila),u(fila+4)
        print('  fila',f,'pares',n)
        for i in range(min(n,60)):
            print('    %r = %r' % (fstr(datos+i*32), fstr(datos+i*32+12)))
