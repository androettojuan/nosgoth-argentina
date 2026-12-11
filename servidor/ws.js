// WebSocket mínimo (RFC 6455) sin dependencias: sólo lo que necesita el emulador.
'use strict';
const crypto = require('crypto');

const GUID = '258EAFA5-E914-47DA-95CA-C5AB0DC85B11';

class WsConn {
  constructor(socket, req, onEvent) {
    this.socket = socket;
    this.req = req;
    this.open = true;
    this.buf = Buffer.alloc(0);
    this.fragments = [];
    this.onEvent = onEvent; // (tipo, datos)
    socket.setNoDelay(true);
    socket.on('data', (d) => this._onData(d));
    socket.on('close', () => this._closed('socket cerrado'));
    socket.on('error', (e) => this._closed('error: ' + e.message));
  }

  send(text) {
    if (!this.open) return false;
    this._frame(0x1, Buffer.from(text, 'utf8'));
    return true;
  }

  close(code = 1000) {
    if (!this.open) return;
    const p = Buffer.alloc(2);
    p.writeUInt16BE(code);
    this._frame(0x8, p);
    this.socket.end();
    this._closed('cerrado por el servidor');
  }

  _frame(opcode, payload) {
    let header;
    const len = payload.length;
    if (len < 126) {
      header = Buffer.from([0x80 | opcode, len]);
    } else if (len < 65536) {
      header = Buffer.alloc(4);
      header[0] = 0x80 | opcode; header[1] = 126; header.writeUInt16BE(len, 2);
    } else {
      header = Buffer.alloc(10);
      header[0] = 0x80 | opcode; header[1] = 127; header.writeBigUInt64BE(BigInt(len), 2);
    }
    try { this.socket.write(Buffer.concat([header, payload])); } catch (_) { /* ignorar */ }
  }

  _onData(d) {
    this.buf = Buffer.concat([this.buf, d]);
    for (;;) {
      if (this.buf.length < 2) return;
      const b0 = this.buf[0], b1 = this.buf[1];
      const fin = (b0 & 0x80) !== 0;
      const opcode = b0 & 0x0f;
      const masked = (b1 & 0x80) !== 0;
      let len = b1 & 0x7f;
      let off = 2;
      if (len === 126) { if (this.buf.length < 4) return; len = this.buf.readUInt16BE(2); off = 4; }
      else if (len === 127) { if (this.buf.length < 10) return; len = Number(this.buf.readBigUInt64BE(2)); off = 10; }
      const maskLen = masked ? 4 : 0;
      if (this.buf.length < off + maskLen + len) return;
      const mask = masked ? this.buf.subarray(off, off + 4) : null;
      const payload = Buffer.from(this.buf.subarray(off + maskLen, off + maskLen + len));
      if (mask) for (let i = 0; i < payload.length; i++) payload[i] ^= mask[i & 3];
      this.buf = this.buf.subarray(off + maskLen + len);

      if (opcode === 0x9) { this._frame(0xA, payload); this.onEvent('ping', null); continue; }
      if (opcode === 0xA) continue;
      if (opcode === 0x8) { this._frame(0x8, payload.subarray(0, 2)); this.socket.end(); this._closed('el cliente cerró'); return; }
      if (opcode === 0x0 || opcode === 0x1 || opcode === 0x2) {
        this.fragments.push(payload);
        if (fin) {
          const all = Buffer.concat(this.fragments);
          this.fragments = [];
          this.onEvent('message', all.toString('utf8'));
        }
      }
    }
  }

  _closed(why) {
    if (!this.open) return;
    this.open = false;
    this.onEvent('close', why);
  }
}

// Completa el handshake. Devuelve la conexión o null.
function accept(req, socket, onEvent) {
  const key = req.headers['sec-websocket-key'];
  if (!key) { socket.destroy(); return null; }
  const acceptKey = crypto.createHash('sha1').update(key + GUID).digest('base64');
  const lines = [
    'HTTP/1.1 101 Switching Protocols',
    'Upgrade: websocket',
    'Connection: Upgrade',
    'Sec-WebSocket-Accept: ' + acceptKey,
  ];
  const proto = req.headers['sec-websocket-protocol'];
  if (proto) lines.push('Sec-WebSocket-Protocol: ' + proto.split(',')[0].trim());
  socket.write(lines.join('\r\n') + '\r\n\r\n');
  return new WsConn(socket, req, onEvent);
}

module.exports = { accept };
