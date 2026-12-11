# Uso: py alternar-parche.py <offset hex> <hex original> <hex nuevo> on|off   (prueba rápida de un parche en Nosgoth.exe)
import sys
p=r'D:\Juegos\SteamLibrary\steamapps\common\nosgoth\Binaries\Win32\Nosgoth.exe'
off=int(sys.argv[1],16); a=bytes.fromhex(sys.argv[2]); b=bytes.fromhex(sys.argv[3]); on=sys.argv[4]=='on'
d=bytearray(open(p,'rb').read())
cur=bytes(d[off:off+len(a)]); assert cur in (a,b), cur.hex()
d[off:off+len(a)]=b if on else a
open(p,'wb').write(d); print(hex(off),'->','nuevo' if on else 'original')
