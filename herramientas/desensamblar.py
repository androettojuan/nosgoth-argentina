"""Desensambla Nosgoth.exe alrededor de una dirección (RVA) y muestra cadenas referenciadas.

Uso: py -3 desensamblar.py <exe> <rva hex> [bytes antes] [bytes después]
     py -3 desensamblar.py <exe> --funcion <rva hex>     (toda la función que contiene la RVA)
     py -3 desensamblar.py <exe> --llamadores <rva hex>  (quién llama a esa función)
"""
import struct
import sys

from capstone import CS_ARCH_X86, CS_MODE_32, Cs

exe = open(sys.argv[1], 'rb').read()
pe = struct.unpack_from('<I', exe, 0x3C)[0]
nsec = struct.unpack_from('<H', exe, pe + 6)[0]
optsz = struct.unpack_from('<H', exe, pe + 20)[0]
base = struct.unpack_from('<I', exe, pe + 24 + 28)[0]
secs = []
for i in range(nsec):
    o = pe + 24 + optsz + i * 40
    name = exe[o:o + 8].rstrip(b'\0').decode()
    vsize, va, rawsize, raw = struct.unpack_from('<IIII', exe, o + 8)
    secs.append((name, va, max(vsize, rawsize), raw))


def rva2off(rva):
    for _, va, size, raw in secs:
        if va <= rva < va + size:
            return rva - va + raw
    return None


def cadena(va):
    off = rva2off(va - base)
    if off is None:
        return None
    b = exe[off:off + 200]
    # UTF-16
    if len(b) > 6 and b[1] == 0 and 32 <= b[0] < 127 and b[3] == 0:
        s = b.decode('utf-16le', 'ignore').split('\0')[0]
        if len(s) >= 3 and all(32 <= ord(c) < 127 for c in s):
            return 'W"' + s + '"'
    s = b.split(b'\0')[0]
    if len(s) >= 4 and all(32 <= c < 127 for c in s):
        return '"' + s.decode() + '"'
    return None


md = Cs(CS_ARCH_X86, CS_MODE_32)
md.detail = False


def listar(inicio, fin, marca=None):
    off = rva2off(inicio)
    for ins in md.disasm(exe[off:off + (fin - inicio)], base + inicio):
        extra = ''
        for tok in ins.op_str.replace('[', ' ').replace(']', ' ').replace(',', ' ').split():
            if tok.startswith('0x'):
                v = int(tok, 16)
                s = cadena(v)
                if s:
                    extra += '  ; ' + s
        flecha = '>>' if marca is not None and ins.address == base + marca else '  '
        print(f'{flecha} {ins.address - base:08x}: {ins.mnemonic:7} {ins.op_str}{extra}')


def inicio_funcion(rva):
    off = rva2off(rva)
    # Buscar hacia atrás relleno int3 (CC CC) seguido del comienzo de función.
    for i in range(off, max(off - 0x4000, 0), -1):
        if exe[i - 1] == 0xCC and exe[i - 2] == 0xCC and exe[i] != 0xCC:
            return rva - (off - i)
    return rva - 0x100


args = sys.argv[2:]
if args[0] == '--funcion':
    rva = int(args[1], 16)
    ini = inicio_funcion(rva)
    print(f'función en {ini:08x}')
    listar(ini, rva + 0x80, rva)
elif args[0] == '--llamadores':
    rva = int(args[1], 16)
    ini = inicio_funcion(rva)
    print(f'función en {ini:08x}; buscando call rel32 hacia ella...')
    text = [s for s in secs if s[0] == '.text'][0]
    _, va, size, raw = text
    for i in range(raw, raw + size - 5):
        if exe[i] == 0xE8:
            dest = va + (i - raw) + 5 + struct.unpack_from('<i', exe, i + 1)[0]
            if dest == ini:
                print(f'  llamado desde {va + (i - raw):08x}')
    # También punteros absolutos (vtables / tablas de funciones nativas)
    objetivo = struct.pack('<I', base + ini)
    i = exe.find(objetivo)
    while i >= 0:
        print(f'  puntero en archivo 0x{i:x}')
        i = exe.find(objetivo, i + 1)
else:
    rva = int(args[0], 16)
    antes = int(args[1], 16) if len(args) > 1 else 0x60
    despues = int(args[2], 16) if len(args) > 2 else 0x30
    listar(rva - antes, rva + despues, rva)
