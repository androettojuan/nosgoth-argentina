"""Lista los miembros (funciones, estados, propiedades) cuyo Outer es la clase dada. Uso: miembros.py <pid> Clase [Clase...]"""
import sys, struct
pid, clases = sys.argv[1], sys.argv[2:]
H = r'C:\Users\juan_\nosgoth-revival\herramientas\volcar-funcion.py'
sys.argv = [sys.argv[0], pid] + [c + '.X' for c in clases]
exec(open(H, encoding='utf-8').read().split("for arg in sys.argv[2:]:\n    clase, func")[0])
regs = list(regiones())
def tipo(o):
    try: return fname(u32(u32(o + 0x34) + 0x2c))
    except Exception: return '?'
for c in clases:
    ci = indice_de.get(c); cobj = None
    for b0, d in regs:
        i = d.find(struct.pack('<II', ci, 0))
        while i >= 0 and cobj is None:
            o = b0 + i - 0x2c
            if i >= 0x2c and tipo(o) == 'Class': cobj = o
            i = d.find(struct.pack('<II', ci, 0), i + 4)
        if cobj: break
    print('==', c, hex(cobj) if cobj else None)
    if not cobj: continue
    try: print('   super:', fname(u32(u32(cobj + 0x3c) + 0x2c)), '/', fname(u32(u32(cobj + 0x40) + 0x2c)))
    except Exception as e: pass
    pat = struct.pack('<I', cobj); res = {}
    for b0, d in regs:
        i = d.find(pat)
        while i >= 0:
            o = b0 + i - 0x28
            if i >= 0x28 and i % 4 == 0:
                t = tipo(o)
                if t in ('Function', 'State') or t.endswith('Property'):
                    try: res.setdefault(t, set()).add(fname(u32(o + 0x2c)))
                    except Exception: pass
            i = d.find(pat, i + 4)
    for t in sorted(res): print('  ', t, ':', ', '.join(sorted(res[t])))
