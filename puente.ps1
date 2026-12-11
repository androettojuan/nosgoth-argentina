# Puente para jugar contra un servidor en otra PC.
# El juego parcheado siempre habla con localhost:3000 (Online Suite, Phosphorous) y localhost:80 (avatares);
# esto escucha ahí y reenvía todo a la PC del servidor. Lo usa jugar.ps1; también se puede correr solo.
# Uso:  powershell -ExecutionPolicy Bypass -File puente.ps1 -Servidor 100.64.0.5 [-Puerto 3000] [-PuertoAvatares 80] [-MientrasCorra Nosgoth]
param(
    [Parameter(Mandatory = $true)][string]$Servidor,
    [int]$Puerto = 3000,
    [int]$PuertoAvatares = 80,
    [int]$PuertoLocal = 3000,
    [string]$MientrasCorra = ''   # nombre de proceso: el puente se cierra cuando ese proceso termina
)
$ErrorActionPreference = 'Stop'

if (-not ('NosgothPuente' -as [type])) {
Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Threading;

public static class NosgothPuente {
    public static string Escuchar(IPAddress ip, int local, string host, int remoto) {
        TcpListener l;
        try { l = new TcpListener(ip, local); l.Start(); }
        catch (Exception e) { return ip + ":" + local + " -> " + e.Message; }
        Thread t = new Thread(delegate () {
            while (true) {
                TcpClient c;
                try { c = l.AcceptTcpClient(); } catch { return; }
                ThreadPool.QueueUserWorkItem(delegate (object o) { Atender(c, host, remoto); });
            }
        });
        t.IsBackground = true;
        t.Start();
        return null;
    }

    static void Atender(TcpClient c, string host, int puerto) {
        TcpClient s = new TcpClient();
        try {
            c.NoDelay = true; s.NoDelay = true;
            s.Connect(host, puerto);
        } catch { c.Close(); s.Close(); return; }
        NetworkStream a = c.GetStream(), b = s.GetStream();
        int vivos = 2;
        ThreadStart fin = delegate () { if (Interlocked.Decrement(ref vivos) == 0) { c.Close(); s.Close(); } };
        Thread t1 = new Thread(delegate () { Copiar(a, b, s.Client); fin(); });
        Thread t2 = new Thread(delegate () { Copiar(b, a, c.Client); fin(); });
        t1.IsBackground = true; t2.IsBackground = true;
        t1.Start(); t2.Start();
    }

    static void Copiar(Stream de, Stream a, Socket destino) {
        byte[] buf = new byte[65536];
        try {
            int n;
            while ((n = de.Read(buf, 0, buf.Length)) > 0) a.Write(buf, 0, n);
        } catch { }
        try { destino.Shutdown(SocketShutdown.Send); } catch { }
    }
}
'@
}

$pares = @(@($PuertoLocal, $Puerto), @(80, $PuertoAvatares))
$ok = 0
foreach ($p in $pares) {
    foreach ($ip in @([System.Net.IPAddress]::Loopback, [System.Net.IPAddress]::IPv6Loopback)) {
        $err = [NosgothPuente]::Escuchar($ip, $p[0], $Servidor, $p[1])
        if ($err) { Write-Host "  (aviso) no pude escuchar en $err" -ForegroundColor DarkYellow } else { $ok++ }
    }
}
if ($ok -eq 0) { Write-Host 'No pude abrir el puente. ¿Hay otro programa usando el puerto 3000?' -ForegroundColor Red; exit 1 }
Write-Host "Puente activo: localhost:$PuertoLocal -> ${Servidor}:$Puerto y localhost:80 -> ${Servidor}:$PuertoAvatares" -ForegroundColor Green

if ($MientrasCorra) {
    Start-Sleep 20
    while (Get-Process $MientrasCorra -ErrorAction SilentlyContinue) { Start-Sleep 5 }
    Write-Host 'El juego se cerró; cierro el puente.'
} else {
    Write-Host 'Dejá esta ventana abierta mientras juegues (Ctrl+C para cerrar).'
    while ($true) { Start-Sleep 60 }
}
