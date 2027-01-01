// A small WebSocket server (RFC 6455, text messages, no extensions), for tests only.
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';

const GUID = '258EAFA5-E914-47DA-95CA-C5AB0DC85B11';

function frame(opcode, body) {
  const n = body.length;
  let head;
  if (n < 126) head = Buffer.from([0x80 | opcode, n]);
  else if (n < 65536) {
    head = Buffer.alloc(4);
    head[0] = 0x80 | opcode;
    head[1] = 126;
    head.writeUInt16BE(n, 2);
  } else {
    head = Buffer.alloc(10);
    head[0] = 0x80 | opcode;
    head[1] = 127;
    head.writeBigUInt64BE(BigInt(n), 2);
  }
  return Buffer.concat([head, body]);
}

/** One open connection. Set `onText` and `onClose`. */
class Peer {
  onText = () => {};
  onClose = () => {};
  #socket;
  #buffer = Buffer.alloc(0);
  #parts = [];
  #open = true;

  constructor(socket, head) {
    this.#socket = socket;
    socket.on('data', (d) => this.#read(d));
    socket.on('error', () => {});
    socket.on('end', () => socket.destroy()); // half a connection is none
    socket.on('close', () => this.#gone());
    if (head.length) queueMicrotask(() => this.#read(head));
  }

  send(message) {
    if (this.#open) this.#socket.write(frame(1, Buffer.from(JSON.stringify(message))));
  }

  close() {
    if (!this.#open) return;
    this.#socket.write(frame(8, Buffer.from([0x03, 0xe8])));
    this.#socket.end();
  }

  /** The program behind it died: no close frame. */
  cut() {
    this.#socket.destroy();
  }

  #gone() {
    if (!this.#open) return;
    this.#open = false;
    this.onClose();
  }

  #read(data) {
    this.#buffer = Buffer.concat([this.#buffer, data]);
    for (;;) {
      const b = this.#buffer;
      if (b.length < 2) return;
      let n = b[1] & 0x7f;
      let at = 2;
      if (n === 126) {
        if (b.length < 4) return;
        n = b.readUInt16BE(2);
        at = 4;
      } else if (n === 127) {
        if (b.length < 10) return;
        n = Number(b.readBigUInt64BE(2));
        at = 10;
      }
      if (!(b[1] & 0x80)) return this.cut(); // a client must mask
      if (b.length < at + 4 + n) return;
      const mask = b.subarray(at, at + 4);
      const body = Buffer.from(b.subarray(at + 4, at + 4 + n));
      for (let i = 0; i < n; i++) body[i] ^= mask[i & 3];
      this.#buffer = b.subarray(at + 4 + n);
      const opcode = b[0] & 0x0f;
      if (opcode === 8) {
        this.close();
        return this.#gone();
      }
      if (opcode === 9) this.#socket.write(frame(10, body));
      else if (opcode <= 2) {
        this.#parts.push(body);
        if (b[0] & 0x80) {
          const text = Buffer.concat(this.#parts).toString('utf8');
          this.#parts = [];
          this.onText(text);
        }
      }
    }
  }
}

/**
 * Listens on 127.0.0.1. `accept(headers)` returns false to refuse with 403.
 * Resolves to `{ port, close() }`, rejects if the port is taken.
 */
export function listen(port, accept, onPeer) {
  const server = createServer((_, res) => res.writeHead(426).end());
  const sockets = new Set();
  server.on('connection', (s) => {
    sockets.add(s);
    s.on('close', () => sockets.delete(s));
  });
  server.on('upgrade', (req, socket, head) => {
    socket.on('error', () => {});
    if (!accept(req.headers)) {
      socket.end('HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n');
      return;
    }
    const key = createHash('sha1').update(req.headers['sec-websocket-key'] + GUID).digest('base64');
    socket.write(
      'HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n' +
        `Sec-WebSocket-Accept: ${key}\r\n\r\n`,
    );
    onPeer(new Peer(socket, head), req.headers);
  });
  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, '127.0.0.1', () =>
      resolve({
        port: server.address().port,
        close: () =>
          new Promise((done) => {
            server.close(() => done());
            for (const s of sockets) s.destroy();
          }),
      }),
    );
  });
}
