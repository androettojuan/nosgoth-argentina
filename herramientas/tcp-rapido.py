"""Sondea muy rápido la tabla TCP de Windows y anota las conexiones nuevas de los PIDs dados. Uso: tcp-rapido.py <segundos> <pid>..."""
import ctypes, socket, struct, sys, time
seg, pids = float(sys.argv[1]), set(map(int, sys.argv[2:]))
ip = ctypes.WinDLL('iphlpapi')
EST = {1:'CLOSED',2:'LISTEN',3:'SYN_SENT',4:'SYN_RCVD',5:'ESTAB',6:'FIN_WAIT1',7:'FIN_WAIT2',8:'CLOSE_WAIT',9:'CLOSING',10:'LAST_ACK',11:'TIME_WAIT',12:'DELETE_TCB'}
buf = ctypes.create_string_buffer(1 << 20); vistos = set(); t0 = time.time()
print('inicio', time.strftime('%H:%M:%S'), flush=True)
while time.time() - t0 < seg:
    n = ctypes.c_ulong(len(buf))
    if ip.GetExtendedTcpTable(buf, ctypes.byref(n), 0, 2, 5, 0) == 0:  # AF_INET, TCP_TABLE_OWNER_PID_ALL
        cnt = struct.unpack_from('<I', buf.raw, 0)[0]
        for i in range(cnt):
            st, la, lp, ra, rp, pid = struct.unpack_from('<IIIIII', buf.raw, 4 + i * 24)
            if pid not in pids or st == 2: continue
            k = (pid, st, la, lp & 0xffff, ra, rp & 0xffff)
            if k in vistos: continue
            vistos.add(k)
            print(f"{time.time()-t0:7.3f}s pid {pid} {EST.get(st,st):9} {socket.inet_ntoa(struct.pack('<I',la))}:{socket.ntohs(lp&0xffff)} -> {socket.inet_ntoa(struct.pack('<I',ra))}:{socket.ntohs(rp&0xffff)}", flush=True)
    time.sleep(0.001)
print('fin', flush=True)
