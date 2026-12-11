"""Busca en memoria bytecode que llame (0x1C + puntero) a una función de script y dice en qué función está.
Uso: py -3 quien-llama.py <pid> <dir_hex_UFunction>"""
import struct, sys
exec(open('volcar-funcion.py', encoding='utf-8').read().split("indice_de = {}")[0])
objetivo = int(sys.argv[2], 16)
pat = b'\x1c' + struct.pack('<I', objetivo)
for base, d in regiones():
    i = d.find(pat)
    while i >= 0:
        dir_ = base + i
        # buscar el UFunction dueño: un objeto cuyo Script.ptr <= dir_ < ptr+num (buscar hacia atrás no es trivial):
        print(f'llamada en 0x{dir_:08x}  contexto: {d[max(0,i-40):i+20].hex()}')
        i = d.find(pat, i + 1)

def duena(dir_):
    for base, d in regiones():
        for k in range(0, len(d) - 12, 4):
            ptr, num = struct.unpack_from('<II', d, k)
            if ptr <= dir_ < ptr + num and num < 100000 and dir_ - ptr < 0x10000:
                obj = base + k - 0x54
                try:
                    if fname(u32(u32(obj + 0x34) + 0x2c)) in ('Function', 'State'):
                        return nombre_objeto(obj), dir_ - ptr
                except Exception:
                    pass
    return None, None

for a in sys.argv[3:]:
    print(a, duena(int(a, 16)))
