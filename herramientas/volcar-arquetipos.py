"""Vuelca la lista de arquetipos del juego (ArchetypeList_K.ArchetypeData): id, tipo y ruta del objeto.
Uso: py -3 volcar-arquetipos.py <pid> <dir. hex del ArchetypeList_K transitorio> > salida.tsv"""
import ctypes,sys,struct
from ctypes import wintypes as wt
k=ctypes.WinDLL('kernel32'); k.OpenProcess.restype=wt.HANDLE
k.ReadProcessMemory.argtypes=[wt.HANDLE,ctypes.c_void_p,ctypes.c_void_p,ctypes.c_size_t,ctypes.POINTER(ctypes.c_size_t)]
h=k.OpenProcess(0x10,False,int(sys.argv[1]))
def rd(a,n):
    b=ctypes.create_string_buffer(n); r=ctypes.c_size_t()
    return b.raw if k.ReadProcessMemory(h,a,b,n,ctypes.byref(r)) else b'\0'*n
u=lambda a: struct.unpack('<I',rd(a,4))[0]
lst=int(sys.argv[2],16); a,n=u(lst+0x40),u(lst+0x44)
d=rd(a,n*0x1c)
for i in range(n):
    p,ln,_,ni,nn,aid,tipo=struct.unpack_from('<IIIIIii',d,i*0x1c)
    ruta=rd(p,ln*2).decode('utf-16le','replace').rstrip('\0') if p and 0<ln<400 else ''
    print(f'{aid}\t{tipo}\t{ruta}')
