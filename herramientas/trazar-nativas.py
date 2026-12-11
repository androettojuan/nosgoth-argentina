"""Registra en orden las llamadas a funciones nativas de UnrealScript de Nosgoth.exe.

Uso: py -3 trazar-nativas.py <pid> <segundos> <regex de nombres> [nativas.json]
Ejemplo: py -3 trazar-nativas.py 1234 60 "OnlineSuite|Phosphorous|Gaia"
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
k32.WaitForDebugEvent.argtypes = [ctypes.c_void_p, wt.DWORD]
k32.ContinueDebugEvent.argtypes = [wt.DWORD, wt.DWORD, wt.DWORD]
k32.OpenThread.restype = wt.HANDLE
k32.OpenProcess.restype = wt.HANDLE
k32.ReadProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
k32.WriteProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
k32.Wow64GetThreadContext.argtypes = [wt.HANDLE, ctypes.c_void_p]
k32.Wow64SetThreadContext.argtypes = [wt.HANDLE, ctypes.c_void_p]
DBG_CONTINUE, NOT_HANDLED = 0x00010002, 0x80010001

pid, limite, patron = int(sys.argv[1]), float(sys.argv[2]), re.compile(sys.argv[3])
ruta_mapa = sys.argv[4] if len(sys.argv) > 4 else os.path.join(os.path.dirname(__file__), 'nativas.json')
mapa = {k: v for k, v in json.load(open(ruta_mapa)).items() if patron.search(k)}
# Puntos extra donde mostrar EAX: variable de entorno EXTRA="a68af3:EstadoSEM,a68b62:Otro"
for item in filter(None, os.environ.get('EXTRA', '').split(',')):
    rva, etiqueta = item.split(':', 1)
    mapa['@' + etiqueta] = int(rva, 16)

if not k32.DebugActiveProcess(pid):
    sys.exit(f'No pude engancharme: {ctypes.get_last_error()}')
k32.DebugSetProcessKillOnExit(False)
hproc = k32.OpenProcess(0x0010 | 0x0400 | 0x0020 | 0x0008, False, pid)


def leer(a, n):
    b = ctypes.create_string_buffer(n)
    r = ctypes.c_size_t()
    if k32.ReadProcessMemory(hproc, ctypes.c_void_p(a), b, n, ctypes.byref(r)) and r.value:
        return b.raw[:r.value]
    return None


def escribir(a, d):
    r = ctypes.c_size_t()
    return k32.WriteProcessMemory(hproc, ctypes.c_void_p(a), d, len(d), ctypes.byref(r))


bps, pendiente, ultimo = {}, {}, {}
BASE = 0
ev = ctypes.create_string_buffer(256)
t0 = time.time()
while time.time() - t0 < limite:
    if not k32.WaitForDebugEvent(ev, 500):
        continue
    code, epid, tid = struct.unpack_from('<III', ev.raw, 0)
    cont = DBG_CONTINUE
    if code == 3:  # CREATE_PROCESS: poner los puntos de interrupción
        hfile, _, _, base = struct.unpack_from("<QQQQ", ev.raw, 16)
        BASE = base
        for nm, rva in mapa.items():
            a = base + rva
            if a in bps:
                continue
            o = leer(a, 1)
            if o and escribir(a, b'\xCC'):
                bps[a] = (nm, o)
        print(f'{len(bps)} nativas vigiladas')
        sys.stdout.flush()
        if hfile:
            k32.CloseHandle(wt.HANDLE(hfile))
    elif code == 1:
        exc = struct.unpack_from('<I', ev.raw, 16)[0]
        addr = struct.unpack_from('<Q', ev.raw, 32)[0]
        if exc in (0x80000003, 0x4000001F) and addr in bps:
            nm, o = bps[addr]
            ht = k32.OpenThread(0x0008 | 0x0010 | 0x0040, False, tid)
            ctx = ctypes.create_string_buffer(716)
            struct.pack_into('<I', ctx, 0, 0x10007)
            k32.Wow64GetThreadContext(ht, ctx)
            if nm.startswith('@'):
                eax = struct.unpack_from('<I', ctx.raw, 0xB0)[0]
                if os.environ.get('SOLO_CAMBIOS') and ultimo.get('val' + nm) == eax:
                    escribir(addr, o)
                    struct.pack_into('<I', ctx, 0xB8, addr)
                    struct.pack_into('<I', ctx, 0xC0, struct.unpack_from('<I', ctx.raw, 0xC0)[0] | 0x100)
                    k32.Wow64SetThreadContext(ht, ctx)
                    k32.CloseHandle(wt.HANDLE(ht))
                    pendiente[tid] = addr
                    k32.ContinueDebugEvent(epid, tid, DBG_CONTINUE)
                    continue
                ultimo['val' + nm] = eax
                if nm.startswith('@M:'):
                    # Mapa de resultado (ServiceOperationResult): esi = fila, [esp+4] = FString de la clave buscada.
                    esi = struct.unpack_from('<I', ctx.raw, 0xA0)[0]
                    esp = struct.unpack_from('<I', ctx.raw, 0xC4)[0]
                    u = lambda d: struct.unpack_from('<I', leer(d, 4) or bytes(4))[0]
                    def fs(d):
                        pp, n = u(d), u(d + 4)
                        return (leer(pp, min(n, 120) * 2) or b'').decode('utf-16le', 'replace').rstrip(chr(0)) if pp and 0 < n < 4000 else ''
                    if ultimo.get('cuenta' + nm, 0) < int(os.environ.get('MAX_MAPAS', '4')):
                        ultimo['cuenta' + nm] = ultimo.get('cuenta' + nm, 0) + 1
                        datos, n = u(esi), u(esi + 4)
                        print(f"[{time.time() - t0:6.2f}s]   {nm[3:]}: busca {fs(u(esp + 4))!r} entre {n} claves")
                        for i in range(min(n, 40)):
                            par = datos + i * 32
                            print(f"        {fs(par)!r} tipo={(leer(par + 12, 1) or b'?')[0]} valor={u(par + 16):#x}")
                        sys.stdout.flush()
                    escribir(addr, o)
                    struct.pack_into('<I', ctx, 0xB8, addr)
                    struct.pack_into('<I', ctx, 0xC0, struct.unpack_from('<I', ctx.raw, 0xC0)[0] | 0x100)
                    k32.Wow64SetThreadContext(ht, ctx)
                    k32.CloseHandle(wt.HANDLE(ht))
                    pendiente[tid] = addr
                    k32.ContinueDebugEvent(epid, tid, DBG_CONTINUE)
                    continue
                if nm.startswith('@S:'):
                    txt = (leer(eax, 200) or b'').split(bytes(1))[0]
                    print(f"[{time.time() - t0:6.2f}s]   {nm[3:]}: {txt!r}")
                    sys.stdout.flush()
                    escribir(addr, o)
                    struct.pack_into('<I', ctx, 0xB8, addr)
                    struct.pack_into('<I', ctx, 0xC0, struct.unpack_from('<I', ctx.raw, 0xC0)[0] | 0x100)
                    k32.Wow64SetThreadContext(ht, ctx)
                    k32.CloseHandle(wt.HANDLE(ht))
                    pendiente[tid] = addr
                    k32.ContinueDebugEvent(epid, tid, DBG_CONTINUE)
                    continue
                ecx_v = struct.unpack_from('<I', ctx.raw, 0xAC)[0]
                vt = struct.unpack_from('<I', leer(ecx_v, 4) or bytes(4))[0]
                print(f"[{time.time() - t0:6.2f}s]   {nm[1:]}: eax={eax:#x} (al={eax & 0xff}) rva_si_codigo={eax - BASE:#x}  ecx={ecx_v:#x} vtabla_rva={vt - BASE:#x}")
                sys.stdout.flush()
            # No repetir la misma nativa más de una vez por segundo (evita spam de Tick).
            elif time.time() - ultimo.get(nm, 0) > 1:
                print(f'[{time.time() - t0:6.2f}s] {nm}')
                sys.stdout.flush()
            ultimo[nm] = time.time()
            escribir(addr, o)
            struct.pack_into('<I', ctx, 0xB8, addr)
            struct.pack_into('<I', ctx, 0xC0, struct.unpack_from('<I', ctx.raw, 0xC0)[0] | 0x100)
            k32.Wow64SetThreadContext(ht, ctx)
            k32.CloseHandle(wt.HANDLE(ht))
            pendiente[tid] = addr
        elif exc in (0x80000004, 0x4000001E) and tid in pendiente:
            escribir(pendiente.pop(tid), b'\xCC')
        elif exc in (0x80000003, 0x4000001F, 0x406D1388, 0x80000004, 0x4000001E):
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
