"""Parchea en memoria el bytecode de funciones de UnrealScript de un Nosgoth.exe en ejecución.

Uso: py -3 parchear-script.py <pid> [espera_segundos]
Aplica los PARCHES de abajo apenas el juego carga las funciones (reintenta hasta la espera indicada).
"""
import ctypes, struct, sys, time
from ctypes import wintypes as wt

PARCHES = [
    # ServiceOperationResultUserStatus_K.GetAccessInfo: el prefijo "c_access.c_" pasa a "b_access.c_". El juego decide
    # el tipo de cada dato por el prefijo del nombre completo, así que "c_access.c_Game.b_access" quedaba como texto y
    # el acceso siempre daba falso (el servidor dedicado expulsaba a todos). El emulador envía "b_access.c_Game.b_access".
    ('ServiceOperationResultUserStatus_K', 'GetAccessInfo', 0x0d, b'c_access.c_', b'b_access.c_'),
]

pid = sys.argv[1]
espera = float(sys.argv[2]) if len(sys.argv) > 2 else 120
sys.argv = [sys.argv[0], pid] + [f'{c}.{f}' for c, f, *_ in PARCHES]  # volcar-funcion solo indexa estos nombres
src = open(__file__.replace('parchear-script.py', 'volcar-funcion.py'), encoding='utf-8').read()
src = src.split("for arg in sys.argv[2:]:\n    clase, func")[0]
k32 = ctypes.WinDLL('kernel32', use_last_error=True)
k32.OpenProcess.restype = wt.HANDLE
k32.WriteProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
hw = k32.OpenProcess(0x0008 | 0x0020 | 0x0010 | 0x0400, False, int(pid))

pendientes = list(PARCHES)
t0 = time.time()
while pendientes and time.time() - t0 < espera:
    try:
        g = {'__name__': 'parche'}
        exec(src, g)
    except Exception as e:  # nombres todavía no cargados
        time.sleep(2)
        continue
    for parche in list(pendientes):
        clase, func, off, viejo, nuevo = parche
        fi, ci = g['indice_de'].get(func), g['indice_de'].get(clase)
        if fi is None or ci is None:
            continue
        pat = struct.pack('<II', fi, 0)
        for b0, d in g['regiones']():
            i = d.find(pat)
            hecho = False
            while i >= 0:
                o = b0 + i - 0x2c
                try:
                    ok = i >= 0x2c and g['u32'](g['u32'](o + 0x28) + 0x2c) == ci and g['fname'](g['u32'](g['u32'](o + 0x34) + 0x2c)) == 'Function'
                except Exception:
                    ok = False
                if ok:
                    ptr, num = struct.unpack('<II', g['leer'](o + 0x54, 8))
                    actual = g['leer'](ptr + off, len(nuevo))
                    if actual == nuevo:
                        print(f'{clase}.{func}: ya estaba parcheada')
                    elif actual == viejo:
                        r = ctypes.c_size_t()
                        k32.WriteProcessMemory(hw, ctypes.c_void_p(ptr + off), nuevo, len(nuevo), ctypes.byref(r))
                        print(f'{clase}.{func}: parcheada ({r.value} bytes)')
                    else:
                        print(f'{clase}.{func}: bytes inesperados {actual.hex() if actual else None}, no toco nada')
                    pendientes.remove(parche)
                    hecho = True
                    break
                i = d.find(pat, i + 4)
            if hecho:
                break
    if pendientes:
        time.sleep(1)
for p in pendientes:
    print(f'{p[0]}.{p[1]}: no la encontré a tiempo')
