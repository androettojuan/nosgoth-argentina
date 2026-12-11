"""Registra cada WinHttpConnect / WinHttpOpenRequest que hace Nosgoth.exe (servidor, puerto y ruta).

Uso: py -3 espiar-winhttp.py <pid> [segundos]
"""
import ctypes
import struct
import sys
import time
from ctypes import wintypes as wt

k32 = ctypes.WinDLL('kernel32', use_last_error=True)
psapi = ctypes.WinDLL('psapi')
k32.WaitForDebugEvent.argtypes = [ctypes.c_void_p, wt.DWORD]
k32.ContinueDebugEvent.argtypes = [wt.DWORD, wt.DWORD, wt.DWORD]
k32.OpenThread.restype = wt.HANDLE
k32.OpenProcess.restype = wt.HANDLE
k32.ReadProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
k32.WriteProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
k32.Wow64GetThreadContext.argtypes = [wt.HANDLE, ctypes.c_void_p]
k32.Wow64SetThreadContext.argtypes = [wt.HANDLE, ctypes.c_void_p]

DBG_CONTINUE, NOT_HANDLED = 0x00010002, 0x80010001
pid = int(sys.argv[1])
limite = float(sys.argv[2]) if len(sys.argv) > 2 else 60
FUNCIONES = {'WinHttpConnect': 'connect', 'WinHttpOpenRequest': 'request', 'WinHttpCrackUrl': 'crack'}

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


def wstr(a):
    b = leer(a, 600) or b''
    return b.decode('utf-16le', 'ignore').split('\0')[0]


def exportaciones(base):
    """Lee la tabla de exportación del módulo cargado en el proceso."""
    h = leer(base, 0x1000)
    pe = struct.unpack_from('<I', h, 0x3C)[0]
    exp_rva = struct.unpack_from('<I', h, pe + 0x78)[0]
    e = leer(base + exp_rva, 40)
    n_nombres = struct.unpack_from('<I', e, 24)[0]
    funcs, nombres, ords = struct.unpack_from('<III', e, 28)
    out = {}
    tabla_n = leer(base + nombres, 4 * n_nombres)
    tabla_o = leer(base + ords, 2 * n_nombres)
    for i in range(n_nombres):
        nm = (leer(base + struct.unpack_from('<I', tabla_n, 4 * i)[0], 64) or b'').split(b'\0')[0].decode('latin1')
        if nm in FUNCIONES:
            o = struct.unpack_from('<H', tabla_o, 2 * i)[0]
            out[nm] = base + struct.unpack_from('<I', leer(base + funcs + 4 * o, 4), 0)[0]
    return out


bps = {}        # dirección -> (nombre, byte original)
pendiente = {}  # hilo -> dirección a re-armar tras el paso simple
ev = ctypes.create_string_buffer(256)
t0 = time.time()


def contexto(tid):
    ht = k32.OpenThread(0x0008 | 0x0010 | 0x0040, False, tid)
    ctx = ctypes.create_string_buffer(716)
    struct.pack_into('<I', ctx, 0, 0x10007)
    k32.Wow64GetThreadContext(ht, ctx)
    return ht, ctx


while time.time() - t0 < limite:
    if not k32.WaitForDebugEvent(ev, 500):
        continue
    code, epid, tid = struct.unpack_from('<III', ev.raw, 0)
    cont = DBG_CONTINUE
    if code == 6:  # LOAD_DLL
        hfile, base = struct.unpack_from('<QQ', ev.raw, 16)
        nb = ctypes.create_unicode_buffer(520)
        psapi.GetMappedFileNameW(hproc, ctypes.c_void_p(base), nb, 520)
        if nb.value.lower().endswith('winhttp.dll'):
            for nm, a in exportaciones(base).items():
                orig = leer(a, 1)
                if orig and escribir(a, b'\xCC'):
                    bps[a] = (nm, orig)
            print('bps en winhttp:', {v[0]: hex(k) for k, v in bps.items()})
            sys.stdout.flush()
        if hfile:
            k32.CloseHandle(wt.HANDLE(hfile))
    elif code == 1:
        exc = struct.unpack_from('<I', ev.raw, 16)[0]
        addr = struct.unpack_from('<Q', ev.raw, 32)[0]
        if exc in (0x80000003, 0x4000001F) and addr in bps:
            nm, orig = bps[addr]
            ht, ctx = contexto(tid)
            esp = struct.unpack_from('<I', ctx.raw, 0xC4)[0]
            args = struct.unpack_from('<6I', leer(esp + 4, 24) or b'\0' * 24)
            if nm == 'WinHttpConnect':
                print(f'[{time.time() - t0:6.2f}s] CONNECT {wstr(args[1])}:{args[2]}')
            elif nm == 'WinHttpOpenRequest':
                print(f'[{time.time() - t0:6.2f}s] REQUEST {wstr(args[1]) or "GET"} {wstr(args[2])}')
            else:
                print(f'[{time.time() - t0:6.2f}s] URL {wstr(args[0])}')
            sys.stdout.flush()
            escribir(addr, orig)
            struct.pack_into('<I', ctx, 0xB8, addr)  # volver a ejecutar la instrucción
            fl = struct.unpack_from('<I', ctx.raw, 0xC0)[0]
            struct.pack_into('<I', ctx, 0xC0, fl | 0x100)  # paso simple para re-armar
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

for a, (nm, orig) in bps.items():
    escribir(a, orig)
k32.DebugActiveProcessStop(pid)
print('Fin.')
