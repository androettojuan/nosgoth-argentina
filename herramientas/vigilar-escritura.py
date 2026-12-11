"""Vigila escrituras sobre un campo de un objeto con registros de depuración (hardware).

Uso: py -3 vigilar-escritura.py <pid> <segundos> <rva_bp_hex> <registro_objeto> <desplazamiento_hex>
  rva_bp: punto del código donde <registro_objeto> apunta al objeto (se usa una sola vez para obtener la dirección).
Ejemplo: py -3 vigilar-escritura.py 1234 60 a92866 ecx 14
"""
import ctypes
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
k32.CreateToolhelp32Snapshot.restype = wt.HANDLE
k32.ReadProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
k32.WriteProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
DBG_CONTINUE, NOT_HANDLED = 0x00010002, 0x80010001
REG = {'edi': 0x9C, 'esi': 0xA0, 'ebx': 0xA4, 'edx': 0xA8, 'ecx': 0xAC, 'eax': 0xB0, 'ebp': 0xB4}

pid, limite = int(sys.argv[1]), float(sys.argv[2])
bp_rva, reg_obj, desp = int(sys.argv[3], 16), sys.argv[4], int(sys.argv[5], 16)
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


def escribir(a, d):
    r = ctypes.c_size_t()
    return k32.WriteProcessMemory(hproc, ctypes.c_void_p(a), d, len(d), ctypes.byref(r))


class TE32(ctypes.Structure):
    _fields_ = [('dwSize', wt.DWORD), ('cntUsage', wt.DWORD), ('th32ThreadID', wt.DWORD), ('th32OwnerProcessID', wt.DWORD),
                ('tpBasePri', ctypes.c_long), ('tpDeltaPri', ctypes.c_long), ('dwFlags', wt.DWORD)]


def hilos():
    snap = k32.CreateToolhelp32Snapshot(0x4, 0)
    te = TE32()
    te.dwSize = ctypes.sizeof(te)
    ok = k32.Thread32First(snap, ctypes.byref(te))
    while ok:
        if te.th32OwnerProcessID == pid:
            yield te.th32ThreadID
        ok = k32.Thread32Next(snap, ctypes.byref(te))
    k32.CloseHandle(snap)


def poner_watch(direccion):
    """DR0 = direccion, DR7: L0=1, R/W0=01 (escritura), LEN0=11 (4 bytes)."""
    n = 0
    for t in hilos():
        ht = k32.OpenThread(0x0008 | 0x0010 | 0x0002, False, t)  # GET/SET_CONTEXT, SUSPEND
        if not ht:
            continue
        ctx = ctypes.create_string_buffer(716)
        struct.pack_into('<I', ctx, 0, 0x10010)  # WOW64_CONTEXT_DEBUG_REGISTERS
        if k32.Wow64GetThreadContext(ht, ctx):
            struct.pack_into('<I', ctx, 4, direccion)
            dr7 = struct.unpack_from('<I', ctx.raw, 0x18)[0]
            dr7 = (dr7 & ~(0xF << 16)) | 1 | (0b01 << 16) | (0b11 << 18)
            struct.pack_into('<I', ctx, 0x18, dr7)
            if k32.Wow64SetThreadContext(ht, ctx):
                n += 1
        k32.CloseHandle(wt.HANDLE(ht))
    return n


BASE, bp_addr, orig, objetivo = 0, None, None, None
ev = ctypes.create_string_buffer(256)
t0 = time.time()
while time.time() - t0 < limite:
    if not k32.WaitForDebugEvent(ev, 500):
        continue
    code, epid, tid = struct.unpack_from('<III', ev.raw, 0)
    cont = DBG_CONTINUE
    if code == 3:
        hfile, _, _, BASE = struct.unpack_from('<QQQQ', ev.raw, 16)
        bp_addr = BASE + bp_rva
        orig = leer(bp_addr, 1)
        escribir(bp_addr, b'\xCC')
        if hfile:
            k32.CloseHandle(wt.HANDLE(hfile))
    elif code == 1:
        exc = struct.unpack_from('<I', ev.raw, 16)[0]
        addr = struct.unpack_from('<Q', ev.raw, 32)[0]
        ht = k32.OpenThread(0x0008 | 0x0010 | 0x0040, False, tid)
        ctx = ctypes.create_string_buffer(716)
        struct.pack_into('<I', ctx, 0, 0x10017)  # control|integer|segments|debug
        k32.Wow64GetThreadContext(ht, ctx)
        if exc in (0x80000003, 0x4000001F) and addr == bp_addr:
            obj = struct.unpack_from('<I', ctx.raw, REG[reg_obj])[0]
            objetivo = obj + desp
            escribir(bp_addr, orig)
            struct.pack_into('<I', ctx, 0xB8, bp_addr)
            k32.Wow64SetThreadContext(ht, ctx)
            print(f'objeto en 0x{obj:08x}; vigilando escrituras en 0x{objetivo:08x} (valor actual {struct.unpack("<I", leer(objetivo, 4))[0]})')
            print(f'watch puesto en {poner_watch(objetivo)} hilos')
            sys.stdout.flush()
        elif exc in (0x80000004, 0x4000001E) and objetivo:
            dr6 = struct.unpack_from('<I', ctx.raw, 0x14)[0]
            if dr6 & 1:
                eip = struct.unpack_from('<I', ctx.raw, 0xB8)[0]
                esp = struct.unpack_from('<I', ctx.raw, 0xC4)[0]
                val = struct.unpack('<I', leer(objetivo, 4))[0]
                rets = []
                for k in range(0, 0x400, 4):
                    v = struct.unpack('<I', leer(esp + k, 4) or bytes(4))[0]
                    if BASE <= v < BASE + 0x2000000:
                        rets.append(f'+0x{v - BASE:x}')
                print(f'[{time.time() - t0:6.2f}s] escritura: nuevo valor={val} desde +0x{eip - BASE:x}  pila: ' + ' '.join(rets[:14]))
                sys.stdout.flush()
                struct.pack_into('<I', ctx, 0x14, 0)
                k32.Wow64SetThreadContext(ht, ctx)
        elif exc in (0x80000003, 0x4000001F, 0x406D1388, 0x80000004, 0x4000001E):
            cont = DBG_CONTINUE
        else:
            cont = NOT_HANDLED
        k32.CloseHandle(wt.HANDLE(ht))
    elif code == 2 and objetivo:  # hilo nuevo: también vigilarlo
        poner_watch(objetivo)
    elif code == 5:
        print('El juego terminó.')
        k32.ContinueDebugEvent(epid, tid, DBG_CONTINUE)
        break
    k32.ContinueDebugEvent(epid, tid, cont)
k32.DebugActiveProcessStop(pid)
print('Fin.')
