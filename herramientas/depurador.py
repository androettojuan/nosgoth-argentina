"""Depurador mínimo: se engancha a Nosgoth.exe (32 bits) y registra violaciones de acceso con su pila.

Uso: py -3 depurador.py <pid> [segundos]
Escribe el resultado en pantalla. Deja pasar todas las excepciones al juego (no cambia su comportamiento).
"""
import ctypes
import struct
import sys
import time
from ctypes import wintypes as wt

k32 = ctypes.WinDLL('kernel32', use_last_error=True)

DBG_CONTINUE = 0x00010002
DBG_EXCEPTION_NOT_HANDLED = 0x80010001
EXCEPTION_DEBUG_EVENT = 1
CREATE_PROCESS_DEBUG_EVENT = 3
EXIT_PROCESS_DEBUG_EVENT = 5
LOAD_DLL_DEBUG_EVENT = 6
BREAKPOINTS = (0x80000003, 0x4000001F)  # int3 nativo y de WOW64

k32.WaitForDebugEvent.argtypes = [ctypes.c_void_p, wt.DWORD]
k32.ContinueDebugEvent.argtypes = [wt.DWORD, wt.DWORD, wt.DWORD]
k32.OpenThread.restype = wt.HANDLE
k32.OpenProcess.restype = wt.HANDLE
k32.ReadProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
k32.Wow64GetThreadContext.argtypes = [wt.HANDLE, ctypes.c_void_p]

pid = int(sys.argv[1])
limite = float(sys.argv[2]) if len(sys.argv) > 2 else 120
# Punto de interrupción opcional: RVA en Nosgoth.exe donde EAX apunta a una cadena ASCII a mostrar.
BP_RVA = int(sys.argv[3], 16) if len(sys.argv) > 3 else None
k32.WriteProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
k32.Wow64SetThreadContext.argtypes = [wt.HANDLE, ctypes.c_void_p]
bp = {}  # dirección -> byte original

if not k32.DebugActiveProcess(pid):
    sys.exit(f'No pude engancharme al proceso {pid}: error {ctypes.get_last_error()}')
k32.DebugSetProcessKillOnExit(False)
hproc = k32.OpenProcess(0x0010 | 0x0400 | 0x0020 | 0x0008, False, pid)  # VM_READ|QUERY|VM_WRITE|VM_OPERATION


def escribir(addr, datos):
    n = ctypes.c_size_t()
    return k32.WriteProcessMemory(hproc, ctypes.c_void_p(addr), datos, len(datos), ctypes.byref(n))


def leer(addr, n):
    b = ctypes.create_string_buffer(n)
    r = ctypes.c_size_t()
    if k32.ReadProcessMemory(hproc, ctypes.c_void_p(addr), b, n, ctypes.byref(r)) and r.value:
        return b.raw[:r.value]
    return None


modulos = {}  # base -> nombre (aprox. por tamaño de imagen)


def tam_imagen(base):
    h = leer(base, 0x400)
    if not h or h[:2] != b'MZ':
        return 0
    pe = struct.unpack_from('<I', h, 0x3C)[0]
    return struct.unpack_from('<I', h, pe + 80)[0] if pe + 84 <= len(h) else 0


psapi = ctypes.WinDLL('psapi')


def nombre_mapeado(base):
    b = ctypes.create_unicode_buffer(520)
    if psapi.GetMappedFileNameW(hproc, ctypes.c_void_p(base), b, 520):
        return b.value.split('\\')[-1]
    return None


def nombre_dll(info_ptr, unicode_flag, base=None):
    if base is not None:
        n = nombre_mapeado(base)
        if n:
            return n
    if not info_ptr:
        return '?'
    p = leer(info_ptr, 8)
    if not p:
        return '?'
    ptr = struct.unpack_from('<Q', p)[0] or struct.unpack_from('<I', p)[0]
    s = leer(ptr, 520)
    if not s:
        return '?'
    s = s.decode('utf-16le', 'ignore') if unicode_flag else s.decode('latin1', 'ignore')
    return s.split('\0')[0].split('\\')[-1]


def donde(a):
    for b, (n, t) in modulos.items():
        if b <= a < b + t:
            return f'{n}+0x{a - b:x}'
    return f'0x{a:x}'


ev = ctypes.create_string_buffer(256)
t0 = time.time()
vistos = 0
while time.time() - t0 < limite:
    if not k32.WaitForDebugEvent(ev, 500):
        continue
    code, epid, tid = struct.unpack_from('<III', ev.raw, 0)
    cont = DBG_CONTINUE
    if code == CREATE_PROCESS_DEBUG_EVENT:
        hfile = struct.unpack_from('<Q', ev.raw, 16)[0]
        base = struct.unpack_from('<Q', ev.raw, 16 + 24)[0]  # lpBaseOfImage
        if hfile:
            k32.CloseHandle(wt.HANDLE(hfile))
        modulos[base] = ('Nosgoth.exe', tam_imagen(base) or 0x2000000)
        if BP_RVA is not None:
            a = base + BP_RVA
            orig = leer(a, 1)
            if orig and escribir(a, b'\xCC'):
                bp[a] = orig
                print(f'  [bp] puesto en Nosgoth.exe+0x{BP_RVA:x}')
            else:
                print(f'  [bp] no se pudo poner: err {ctypes.get_last_error()}')
    elif code == LOAD_DLL_DEBUG_EVENT:
        hfile, base, _, _, nameptr = struct.unpack_from('<QQIIQ', ev.raw, 16)
        uni = struct.unpack_from('<H', ev.raw, 16 + 32)[0]
        modulos[base] = (nombre_dll(nameptr, uni, base), tam_imagen(base) or 0x10000)
        if hfile:
            k32.CloseHandle(wt.HANDLE(hfile))
    elif code == EXCEPTION_DEBUG_EVENT:
        exc = struct.unpack_from('<I', ev.raw, 16)[0]
        addr = struct.unpack_from('<Q', ev.raw, 16 + 16)[0]
        first = struct.unpack_from('<I', ev.raw, 16 + 152)[0]
        if exc in BREAKPOINTS and addr in bp:
            cont = DBG_CONTINUE
            ht = k32.OpenThread(0x0008 | 0x0010 | 0x0040, False, tid)  # GET|SET_CONTEXT|QUERY
            ctx = ctypes.create_string_buffer(716)
            struct.pack_into('<I', ctx, 0, 0x10007)
            if ht and k32.Wow64GetThreadContext(ht, ctx):
                eax = struct.unpack_from('<I', ctx.raw, 0xB0)[0]
                ebp = struct.unpack_from('<I', ctx.raw, 0xB4)[0]
                s = (leer(eax, 200) or b'').split(b'\0')[0]
                print(f'  [bp] eax={eax:#x} EAX -> {s!r}')
                def cadenas_r(p, etiqueta, prof=0):
                    b = leer(p, 64) or b''
                    txt = b.split(b'\0')[0]
                    w = b.decode('utf-16le', 'ignore').split('\0')[0]
                    if len(txt) >= 2 and all(32 <= c < 127 for c in txt):
                        print(f'  [bp] {etiqueta}: A{txt!r}')
                    elif len(w) >= 2 and all(32 <= ord(c) < 127 for c in w):
                        print(f'  [bp] {etiqueta}: W{w!r}')
                    elif prof < 2:
                        for k in range(0, min(len(b), 24), 4):
                            cadenas_r(struct.unpack_from('<I', b, k)[0], f'{etiqueta}[{k}]', prof + 1)
                for nombre_r, off_r in (('ecx', 0xAC), ('edx', 0xA8), ('esi', 0xA0), ('edi', 0x9C)):
                    v = struct.unpack_from('<I', ctx.raw, off_r)[0]
                    crudo = leer(v, 32)
                    print(f'  [bp] {nombre_r}={v:#x} ' + (crudo.hex(' ') if crudo else '(no legible)'))
                    cadenas_r(v, nombre_r)
                marco = leer(ebp, 0x20) or b''
                if len(marco) >= 0x14:
                    ret, a1, a2, a3 = struct.unpack_from('<4I', marco, 4)
                    print(f'  [bp] retorno {donde(ret)}  args {a1:#x} {a2:#x} {a3:#x}')

                    def cadenas(p, prof=0):
                        b = leer(p, 64) or b''
                        txt = b.split(b'\0')[0]
                        w = b.decode('utf-16le', 'ignore').split('\0')[0]
                        if len(txt) >= 3 and all(32 <= c < 127 for c in txt):
                            print(f'  [bp] {"  " * prof}{p:#x}: A{txt!r}')
                        elif len(w) >= 3 and all(32 <= ord(c) < 127 for c in w):
                            print(f'  [bp] {"  " * prof}{p:#x}: W{w!r}')
                        elif prof < 2:
                            for k in range(0, min(len(b), 32), 4):
                                cadenas(struct.unpack_from('<I', b, k)[0], prof + 1)
                    for a in (a1, a2, a3):
                        cadenas(a)
                    # retornos más arriba en la pila
                    pila = leer(ebp, 0x400) or b''
                    rets = []
                    for k in range(0, len(pila) - 3, 4):
                        v = struct.unpack_from('<I', pila, k)[0]
                        if donde(v).startswith('Nosgoth.exe+'):
                            rets.append(donde(v))
                    print('  [bp] pila: ' + ' <- '.join(rets[:12]))
                sys.stdout.flush()
                # Restaurar el byte original y volver a ejecutar la instrucción (sin volver a poner el bp).
                escribir(addr, bp.pop(addr))
                struct.pack_into('<I', ctx, 0xB8, addr)
                k32.Wow64SetThreadContext(ht, ctx)
            if ht:
                k32.CloseHandle(wt.HANDLE(ht))
        elif exc in BREAKPOINTS:
            cont = DBG_CONTINUE
        elif exc == 0x406D1388:
            # Excepción para nombrar hilos (MSVC): un depurador debe darla por manejada.
            cont = DBG_CONTINUE
        else:
            cont = DBG_EXCEPTION_NOT_HANDLED
            if exc not in (0x406D1388, 0x40010006):
                print(f'  [exc] 0x{exc:08x} en {donde(addr)} ({"1ra" if first else "2da"})')
            if exc == 0xC00000FD:
                # Desbordamiento de pila: recorrer hacia arriba salteando la función recursiva.
                ht = k32.OpenThread(0x0008 | 0x0040, False, tid)
                ctx = ctypes.create_string_buffer(716)
                struct.pack_into('<I', ctx, 0, 0x10007)
                if ht and k32.Wow64GetThreadContext(ht, ctx):
                    esp = struct.unpack_from('<I', ctx.raw, 0xC4)[0]
                    vistos_r, pos, repetidos = [], esp, 0
                    while pos < esp + 0x4000000 and len(vistos_r) < 25:
                        bloque = leer(pos, 0x1000)
                        if not bloque:
                            break
                        for k in range(0, len(bloque) - 3, 4):
                            v = struct.unpack_from('<I', bloque, k)[0]
                            d = donde(v)
                            if d == 'Nosgoth.exe+0xe593d2':
                                repetidos += 1
                                continue
                            if '+0x' in d and not d.startswith(('KERNEL', 'ntdll')):
                                antes = leer(v - 6, 6) or b''
                                if len(antes) == 6 and (antes[1] == 0xE8 or antes[4] == 0xFF or antes[0] == 0xFF or antes[3] == 0xFF):
                                    if repetidos:
                                        vistos_r.append(d)
                        pos += 0x1000
                    print(f'        recursión x{repetidos}; llamadores: ' + ' <- '.join(vistos_r))
                    sys.stdout.flush()
                if ht:
                    k32.CloseHandle(wt.HANDLE(ht))
            if exc == 0xE06D7363:
                # Excepción C++: info[1] = objeto. Mostrar su mensaje (std::string en +12 o what() en +4).
                info = struct.unpack_from('<4Q', ev.raw, 16 + 32)
                obj = info[1]
                ob = leer(obj, 40)
                print(f'        info={[hex(x) for x in info]} objeto_leido={bool(ob)} err={ctypes.get_last_error()}')
                # Tipos C++ de la excepción: ThrowInfo -> CatchableTypeArray -> TypeDescriptor.name
                ti = leer(info[2], 16)
                if ti:
                    cta = struct.unpack_from('<I', ti, 12)[0]
                    nb = leer(cta, 4)
                    tipos = []
                    for k in range(min(struct.unpack_from('<I', nb, 0)[0] if nb else 0, 6)):
                        ct = struct.unpack_from('<I', leer(cta + 4 + 4 * k, 4) or b'\0\0\0\0', 0)[0]
                        tdp = leer(ct + 4, 4)
                        if tdp:
                            nm = (leer(struct.unpack_from('<I', tdp, 0)[0] + 8, 160) or b'').split(b'\0')[0]
                            tipos.append(nm.decode('latin1'))
                    print('        tipos: ' + ', '.join(tipos))
                    if any('PA_W' in t for t in tipos) and ob:
                        p_txt = struct.unpack_from('<I', ob, 0)[0]
                        txt = (leer(p_txt, 800) or b'').decode('utf-16le', 'ignore').split('\0')[0]
                        print(f'        texto: {txt!r}')
                if ob:
                    for off in (4, 12):
                        p = struct.unpack_from('<I', ob, off)[0]
                        m = leer(p, 300)
                        if m:
                            print(f'        mensaje(+{off}): {m.split(chr(0).encode())[0][:250]!r}')
                    tam, cap = struct.unpack_from('<II', ob, 28)
                    if cap <= 15:
                        print(f'        mensaje(inline): {ob[12:12 + tam]!r}')
                ht = k32.OpenThread(0x0008 | 0x0040, False, tid)
                ctx = ctypes.create_string_buffer(716)
                struct.pack_into('<I', ctx, 0, 0x10007)
                if ht and k32.Wow64GetThreadContext(ht, ctx):
                    esp = struct.unpack_from('<I', ctx.raw, 0xC4)[0]
                    pila = leer(esp, 0x1800) or b''
                    vistos_r = []
                    for i in range(0, len(pila) - 3, 4):
                        v = struct.unpack_from('<I', pila, i)[0]
                        d = donde(v)
                        if '+0x' in d and not d.startswith(('KERNEL', 'ntdll', 'ucrt', 'vcruntime', 'msvcp')):
                            antes = leer(v - 6, 6) or b''
                            if len(antes) == 6 and (antes[1] == 0xE8 or antes[4] == 0xFF or antes[0] == 0xFF or antes[3] == 0xFF):
                                vistos_r.append(d)
                    print('        pila: ' + ' <- '.join(vistos_r[:18]))
                else:
                    print(f'        sin contexto: ht={ht} err={ctypes.get_last_error()}')
                if ht:
                    k32.CloseHandle(wt.HANDLE(ht))
            if exc == 0xC0000005 or (exc not in (0xE06D7363, 0x406D1388, 0x40010006, 0xE0434352, 0x80000001) and not first):
                vistos += 1
                params = struct.unpack_from('<4Q', ev.raw, 16 + 32)
                print(f'\n=== excepción 0x{exc:08x} ({"primera" if first else "segunda"} oportunidad) en {donde(addr)} '
                      f'hilo {tid}  info {params[1]:#x} {params[2]:#x}')
                ht = k32.OpenThread(0x0008 | 0x0040, False, tid)
                ctx = ctypes.create_string_buffer(716)
                struct.pack_into('<I', ctx, 0, 0x10007)
                if ht and k32.Wow64GetThreadContext(ht, ctx):
                    regs = dict(zip(['edi', 'esi', 'ebx', 'edx', 'ecx', 'eax', 'ebp', 'eip'],
                                    struct.unpack_from('<8I', ctx.raw, 0x9C)))
                    regs['esp'] = struct.unpack_from('<I', ctx.raw, 0xC4)[0]
                    print('  ' + '  '.join(f'{k}={v:08x}' for k, v in regs.items()))
                    pila = leer(regs['esp'], 0x3000) or b''
                    print('  pila (posibles retornos):')
                    n = 0
                    for i in range(0, len(pila) - 3, 4):
                        v = struct.unpack_from('<I', pila, i)[0]
                        d = donde(v)
                        if '+0x' in d:
                            antes = leer(v - 6, 6) or b''
                            es_call = len(antes) == 6 and (antes[1] == 0xE8 or antes[4] == 0xFF or antes[0] == 0xFF or antes[3] == 0xFF)
                            if es_call:
                                print(f'    esp+{i:04x}  {d}')
                                n += 1
                                if n > 40:
                                    break
                if ht:
                    k32.CloseHandle(wt.HANDLE(ht))
                sys.stdout.flush()
    elif code == 8:  # OUTPUT_DEBUG_STRING_EVENT
        ptr, uni, largo = struct.unpack_from('<QHH', ev.raw, 16)
        s = leer(ptr, largo * (2 if uni else 1)) or b''
        s = (s.decode('utf-16le', 'ignore') if uni else s.decode('latin1', 'ignore')).rstrip('\0\r\n')
        if s:
            print('  [log] ' + s[:400])
            sys.stdout.flush()
    elif code == EXIT_PROCESS_DEBUG_EVENT:
        print(f'\nEl juego terminó con código 0x{struct.unpack_from("<I", ev.raw, 16)[0]:08x}.')
        k32.ContinueDebugEvent(epid, tid, DBG_CONTINUE)
        break
    k32.ContinueDebugEvent(epid, tid, cont)

k32.DebugActiveProcessStop(pid)
print(f'Fin. Excepciones registradas: {vistos}')
