"""Cuando se llama a ciertas nativas, muestra la pila de llamadas de UnrealScript (nombres de funciones).

Uso: py -3 pila-script.py <pid> <segundos> <regex de nativas>
Ejemplo: py -3 pila-script.py 1234 60 "CreateError|GetLocalizedMessage"

Estructuras UE3 (32 bits): FFrame { vtbl, 3 bools; Node@0x10; Object@0x14; Code@0x18; Locals@0x1c; PreviousFrame@0x20 }
UObject: Outer@0x28, Name(FName índice)@0x2c, Class@0x34. GNames = TArray<FNameEntry*>.
"""
import ctypes
import json
import os
import re
import struct
import sys
import time
from ctypes import wintypes as wt

k32 = ctypes.WinDLL('kernel32', use_last_error=True)
for fn, at in (('WaitForDebugEvent', [ctypes.c_void_p, wt.DWORD]), ('ContinueDebugEvent', [wt.DWORD, wt.DWORD, wt.DWORD]),
               ('Wow64GetThreadContext', [wt.HANDLE, ctypes.c_void_p]), ('Wow64SetThreadContext', [wt.HANDLE, ctypes.c_void_p])):
    getattr(k32, fn).argtypes = at
k32.OpenThread.restype = wt.HANDLE
k32.OpenProcess.restype = wt.HANDLE
k32.ReadProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
k32.WriteProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
DBG_CONTINUE, NOT_HANDLED = 0x00010002, 0x80010001

pid, limite, patron = int(sys.argv[1]), float(sys.argv[2]), re.compile(sys.argv[3])
mapa = {k: v for k, v in json.load(open(os.path.join(os.path.dirname(__file__), 'nativas.json'))).items() if patron.search(k)}
if os.environ.get('OYENTE'):
    mapa['@oyente'] = 0xa928cf
if not k32.DebugActiveProcess(pid):
    sys.exit(f'No pude engancharme: {ctypes.get_last_error()}')
k32.DebugSetProcessKillOnExit(False)
hproc = k32.OpenProcess(0x0010 | 0x0400 | 0x0020 | 0x0008, False, pid)


def leer(a, n):
    b = ctypes.create_string_buffer(n)
    r = ctypes.c_size_t()
    if a and k32.ReadProcessMemory(hproc, ctypes.c_void_p(a), b, n, ctypes.byref(r)) and r.value:
        return b.raw[:r.value]
    return None


def u32(a):
    b = leer(a, 4)
    return struct.unpack('<I', b)[0] if b and len(b) == 4 else 0


def escribir(a, d):
    r = ctypes.c_size_t()
    return k32.WriteProcessMemory(hproc, ctypes.c_void_p(a), d, len(d), ctypes.byref(r))


GNAMES = None
OFF_TEXTO = None


def nombre_entrada(p):
    """Texto de un FNameEntry (prueba desplazamientos habituales y ANSI/UTF-16)."""
    for off in ((OFF_TEXTO,) if OFF_TEXTO is not None else (0x10, 0xC, 0x8, 0x14)):
        b = leer(p + off, 128) or b''
        a = b.split(b'\0')[0]
        if len(a) >= 1 and all(32 <= c < 127 for c in a):
            return a.decode(), off
        w = b.decode('utf-16le', 'ignore').split('\0')[0]
        if len(w) >= 1 and all(32 <= ord(c) < 127 for c in w):
            return w, off
    return None, None


class MBI(ctypes.Structure):
    _fields_ = [('BaseAddress', ctypes.c_void_p), ('AllocationBase', ctypes.c_void_p), ('AllocationProtect', wt.DWORD),
                ('PartitionId', wt.WORD), ('RegionSize', ctypes.c_size_t), ('State', wt.DWORD), ('Protect', wt.DWORD), ('Type', wt.DWORD)]


k32.VirtualQueryEx.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.POINTER(MBI), ctypes.c_size_t]


def regiones():
    addr = 0
    while addr < 0x100000000:
        m = MBI()
        if not k32.VirtualQueryEx(hproc, ctypes.c_void_p(addr), ctypes.byref(m), ctypes.sizeof(m)):
            return
        base, size = m.BaseAddress or 0, m.RegionSize
        if m.State == 0x1000 and not (m.Protect & 0x100) and m.Protect != 1:
            d = leer(base, size)
            if d:
                yield base, d
        addr = base + size


def buscar_gnames(*_):
    """1) Busca la entrada 'None' (texto en +0x10) seguida de 'ByteProperty'. 2) Busca el arreglo que apunta a ella."""
    global GNAMES, OFF_TEXTO
    e0 = None
    for base, d in regiones():
        i = d.find(b'None\x00')
        while i >= 0:
            if d[i + 0x15:i + 0x15 + 13] == b'ByteProperty\x00' and i >= 0x10:
                e0 = base + i - 0x10
                break
            i = d.find(b'None\x00', i + 1)
        if e0:
            break
    if not e0:
        print('No encontré la entrada None')
        return
    patron = struct.pack('<II', e0, e0 + 0x15)
    for base, d in regiones():
        i = d.find(patron)
        if i >= 0 and i % 4 == 0:
            GNAMES, OFF_TEXTO = base + i, 0x10
            print(f'GNames en 0x{GNAMES:08x} (entrada None en 0x{e0:08x})')
            return
    print('No encontré el arreglo de nombres')


def fname(indice):
    if GNAMES is None or indice > 3000000:
        return f'#{indice}'
    e = u32(GNAMES + 4 * indice)
    n, _ = nombre_entrada(e) if e else (None, None)
    return n or f'#{indice}'


def nombre_objeto(o):
    if not o:
        return 'null'
    n = fname(u32(o + 0x2c))
    outer = u32(o + 0x28)
    return (fname(u32(outer + 0x2c)) + '.' + n) if outer else n


bps, pendiente = {}, {}
vistas_pila = set()
ya_volcado = set()
BASE = 0
ev = ctypes.create_string_buffer(256)
t0 = time.time()
while time.time() - t0 < limite:
    if not k32.WaitForDebugEvent(ev, 500):
        continue
    code, epid, tid = struct.unpack_from('<III', ev.raw, 0)
    cont = DBG_CONTINUE
    if code == 3:
        hfile, _, _, base = struct.unpack_from("<QQQQ", ev.raw, 16)
        BASE = base
        pe = u32(base + 0x3C)
        tam = u32(base + pe + 80)
        pass  # la tabla de nombres se busca en el primer punto de interrupción
        for nm, rva in mapa.items():
            o = leer(base + rva, 1)
            if o and escribir(base + rva, b'\xCC'):
                bps[base + rva] = (nm, o)
        print(f'{len(bps)} nativas vigiladas')
        sys.stdout.flush()
        if hfile:
            k32.CloseHandle(wt.HANDLE(hfile))
    elif code == 1:
        exc = struct.unpack_from('<I', ev.raw, 16)[0]
        addr = struct.unpack_from('<Q', ev.raw, 32)[0]
        if exc in (0x80000003, 0x4000001F) and addr in bps:
            nm, o = bps[addr]
            if nm == '@oyente':
                if GNAMES is None:
                    buscar_gnames()
                ht = k32.OpenThread(0x0008 | 0x0010 | 0x0040, False, tid)
                ctx = ctypes.create_string_buffer(716)
                struct.pack_into('<I', ctx, 0, 0x10007)
                k32.Wow64GetThreadContext(ht, ctx)
                edi = struct.unpack_from('<I', ctx.raw, 0x9C)[0]
                ev_idx = u32(BASE + 0x15a10b4 - 0x400000 + 0x400000) if False else u32(BASE + (0x19a10b4 - 0x400000))
                clase = nombre_objeto(u32(edi + 0x34))
                print(f'[{time.time() - t0:6.2f}s] oyente={nombre_objeto(edi)} clase={clase} evento={fname(ev_idx)} operacion={(leer(u32(edi + 0x3c), 200) or b'').decode("utf-16le", "ignore").split(chr(0))[0]!r}')
                sys.stdout.flush()
                escribir(addr, o)
                struct.pack_into('<I', ctx, 0xB8, addr)
                struct.pack_into('<I', ctx, 0xC0, struct.unpack_from('<I', ctx.raw, 0xC0)[0] | 0x100)
                k32.Wow64SetThreadContext(ht, ctx)
                k32.CloseHandle(wt.HANDLE(ht))
                pendiente[tid] = addr
                k32.ContinueDebugEvent(epid, tid, DBG_CONTINUE)
                continue
            if GNAMES is None:
                buscar_gnames()
            ht = k32.OpenThread(0x0008 | 0x0010 | 0x0040, False, tid)
            ctx = ctypes.create_string_buffer(716)
            struct.pack_into('<I', ctx, 0, 0x10007)
            k32.Wow64GetThreadContext(ht, ctx)
            esp = struct.unpack_from('<I', ctx.raw, 0xC4)[0]
            ecx = struct.unpack_from('<I', ctx.raw, 0xAC)[0]
            frame = u32(esp + 4)  # FFrame& Stack (thiscall: this en ecx)
            pila = []
            f = frame
            for _ in range(14):
                if not f:
                    break
                pila.append(nombre_objeto(u32(f + 0x10)))
                f = u32(f + 0x20)
            clave_pila = nm + '|' + ' <- '.join(pila[:4])
            if clave_pila not in vistas_pila:
                vistas_pila.add(clave_pila)
                print(f'[{time.time() - t0:6.2f}s] {nm}  self={nombre_objeto(ecx)}')
                print('      script: ' + ' <- '.join(pila))
                foco = os.environ.get('FOCO')
                marco_foco, fx = None, frame
                for _ in range(14):
                    if not fx:
                        break
                    if foco and foco in nombre_objeto(u32(fx + 0x10)):
                        marco_foco = fx
                        break
                    fx = u32(fx + 0x20)
                if marco_foco and clave_pila not in ya_volcado:
                    ya_volcado.add(clave_pila)
                    # Bytecode de la función de script elegida alrededor de FFrame.Code (+0x18).
                    code_ptr = u32(marco_foco + 0x18)
                    bc = leer(code_ptr - 0x300, 0x900) or b""
                    print(f'      bytecode (Code=0x{code_ptr:08x}, desde -0x300):')
                    for k in range(0, len(bc), 32):
                        ch = bc[k:k + 32]
                        print(f'        {k - 0x300:+05x} {ch.hex(" ")}  ' + ''.join(chr(c) if 32 <= c < 127 else '.' for c in ch))
                    # Decodificación aproximada: llamadas (0x1C puntero, 0x1B FName) y variables (0x00/0x01/0x01 puntero)
                    pasos = []
                    for k in range(0, len(bc) - 5):
                        op = bc[k]
                        if op in (0x1C, 0x00, 0x01, 0x12, 0x35, 0x19):
                            ptr = struct.unpack_from('<I', bc, k + 1)[0]
                            if 0x01000000 < ptr < 0x7f000000 and u32(ptr + 0x34):
                                nm_obj = nombre_objeto(ptr)
                                if not nm_obj.startswith('#') and nm_obj != 'null' and '.' in nm_obj:
                                    pasos.append(f'{k - 0x300:+05x}:{ {0x1C: "llama", 0x00: "local", 0x01: "var", 0x12: "ctx", 0x35: "struct", 0x19: "ctx2"}[op]} {nm_obj}')
                        elif op == 0x1B:
                            idx, num = struct.unpack_from('<II', bc, k + 1)
                            if 0 < idx < 200000 and num == 0:
                                nn = fname(idx)
                                if not nn.startswith('#'):
                                    pasos.append(f'{k - 0x300:+05x}:virtual {nn}')
                    print('      pasos: ' + ' | '.join(pasos))
                    # Nombres (FName) referenciados: pares de 4 bytes índice + 4 bytes número=0
                    nombres = []
                    for k in range(0, len(bc) - 8):
                        idx, num = struct.unpack_from('<II', bc, k)
                        if 0 < idx < 200000 and num == 0:
                            nn = fname(idx)
                            if not nn.startswith('#') and len(nn) > 3 and nn not in nombres:
                                nombres.append(nn)
                    print('      posibles nombres: ' + ', '.join(nombres[:80]))
                if foco and any(foco in x for x in pila):
                    # Pila nativa: valores que apuntan a Nosgoth.exe/Gaia/etc. justo después de un call.
                    crudo = b""
                    for pagina in range(0, 0x20000, 0x1000):
                        trozo = leer(esp + pagina, 0x1000)
                        if not trozo:
                            break
                        crudo += trozo
                    rets = []
                    for k in range(0, len(crudo) - 3, 4):
                        v = struct.unpack_from('<I', crudo, k)[0]
                        if BASE <= v < BASE + 0x2000000:
                            antes = leer(v - 6, 6) or b''
                            if len(antes) == 6 and (antes[1] == 0xE8 or antes[4] == 0xFF or antes[0] == 0xFF or antes[3] == 0xFF):
                                rets.append(f'+0x{v - BASE:x}')
                    print("      nativa: " + " <- ".join(dict.fromkeys(rets).keys().__iter__().__class__ and list(dict.fromkeys(rets))[:60]))
                sys.stdout.flush()
            escribir(addr, o)
            struct.pack_into('<I', ctx, 0xB8, addr)
            struct.pack_into('<I', ctx, 0xC0, struct.unpack_from('<I', ctx.raw, 0xC0)[0] | 0x100)
            k32.Wow64SetThreadContext(ht, ctx)
            k32.CloseHandle(wt.HANDLE(ht))
            pendiente[tid] = addr
        elif exc in (0x80000004, 0x4000001E) and tid in pendiente:
            escribir(pendiente.pop(tid), b'\xCC')
        elif exc in (0x80000003, 0x4000001F, 0x406D1388):
            cont = DBG_CONTINUE
        else:
            cont = NOT_HANDLED
    elif code == 5:
        print('El juego terminó.')
        k32.ContinueDebugEvent(epid, tid, DBG_CONTINUE)
        break
    k32.ContinueDebugEvent(epid, tid, cont)

for a, (nm, o) in bps.items():
    escribir(a, o)
k32.DebugActiveProcessStop(pid)
print('Fin.')
