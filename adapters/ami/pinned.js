// The viewer has no direct network path. Only this process dials the configured
// controller. Release the TLS socket to HTTP (including Upgrade) after checking
// its leaf certificate, even on reconnect or a redirect to the same origin.
import { gunzipSync, inflateSync } from 'node:zlib';
import { createHash } from 'node:crypto';
import { lookup } from 'node:dns/promises';
import { request } from 'node:https';
import { connect } from 'node:tls';
import { isIP } from 'node:net';
import { WebSocket } from 'ws';

export async function controller({ host, port, pin }) {
  if (!/^[\da-f]{64}$/.test(pin) || !/^[A-Za-z0-9.-]+$/.test(host)
      || !Number.isInteger(port) || port <= 0 || port > 65535) throw Error('configuration');
  const origin = new URL('https://' + host + ':' + port).origin;
  const { address } = await lookup(host);
  function dial(_options, next) {
    const socket = connect({
      host: address, port, servername: isIP(host) ? undefined : host,
      // The configured fingerprint is the trust anchor, including for self-signed certificates.
      rejectUnauthorized: false, minVersion: 'TLSv1.2'
    });
    const fail = error => { socket.destroy(); next(error); };
    socket.once('error', fail);
    socket.setTimeout(10000, () => socket.destroy(Error('timeout')));
    socket.once('secureConnect', () => {
      socket.removeListener('error', fail);
      socket.setTimeout(0);
      const raw = socket.getPeerCertificate().raw;
      if (!raw || createHash('sha256').update(raw).digest('hex') !== pin) return fail(Error('pin'));
      next(null, socket);
    });
  }
  function allowed(url) {
    const target = new URL(url);
    return !target.username && !target.password && target.origin === origin;
  }
  async function route(exchange) {
    const req = exchange.request();
    if (!allowed(req.url())) return exchange.abort();
    const headers = await req.allHeaders();
    delete headers['accept-encoding'];
    delete headers['content-length'];
    headers.connection = 'close';
    const body = req.postDataBuffer();
    if (body) headers['content-length'] = String(body.length);
    const answer = await new Promise((resolve, reject) => {
      const outgoing = request(req.url(), { method: req.method(), headers, createConnection: dial }, response => {
        const chunks = [];
        let length = 0;
        response.on('data', chunk => {
          length += chunk.length;
          if (length > 32 * 1024 * 1024) return response.destroy(Error('size'));
          chunks.push(chunk);
        });
        response.on('error', reject);
        response.on('end', () => {
          const headers = { ...response.headers };
          for (const key of ['transfer-encoding', 'connection', 'content-length']) delete headers[key];
          if (headers['set-cookie']) headers['set-cookie'] = headers['set-cookie'].join('\n');
          resolve({ status: response.statusCode, headers, body: Buffer.concat(chunks) });
        });
      });
      outgoing.on('error', reject);
      outgoing.setTimeout(15000, () => outgoing.destroy(Error('timeout')));
      outgoing.end(body);
    });
    const encoding = answer.headers['content-encoding'];
    if (encoding && answer.body.length) {
      const decode = { gzip: gunzipSync, deflate: inflateSync }[encoding];
      if (!decode) throw Error('encoding');
      answer.body = decode(answer.body, { maxOutputLength: 32 * 1024 * 1024 });
      delete answer.headers['content-encoding'];
    }
    await exchange.fulfill(answer);
  }
  // Playwright's WebSocket routing does not expose the browser's requested
  // subprotocol. The viewer uses a binary stream.
  async function socket(context, stream, closed, received) {
    const url = stream.url();
    if (!url.startsWith('wss:') || !allowed(url.replace(/^wss:/, 'https:'))) return stream.close();
    const queue = [];
    let peer;
    stream.onMessage(data => {
      if ((!peer || peer.readyState === WebSocket.CONNECTING) && queue.length < 128) queue.push(data);
      else if (peer?.readyState === WebSocket.OPEN && peer.bufferedAmount < 1048576) peer.send(data);
      else peer?.terminate();
    });
    const cookies = await context.cookies(url.replace(/^wss:/, 'https:'));
    peer = new WebSocket(url, ['binary'], {
      createConnection: dial, origin, handshakeTimeout: 12000, maxPayload: 32 * 1024 * 1024,
      headers: { cookie: cookies.map(c => c.name + '=' + c.value).join('; ') }
    });
    // Verify the transport still works even when the picture is completely static.
    let alive = true;
    const check = setInterval(() => {
      if (peer.readyState !== WebSocket.OPEN) return;
      if (!alive) return peer.terminate();
      alive = false;
      peer.ping();
    }, 12000);
    peer.on('pong', () => { alive = true; });
    peer.on('open', () => { for (const bytes of queue.splice(0)) peer.send(bytes); });
    peer.on('message', (data, binary) => { alive = true; received(); stream.send(binary ? data : data.toString()); });
    peer.on('error', () => peer.terminate());
    peer.on('close', () => { clearInterval(check); closed(); void stream.close().catch(() => {}); });
    stream.onClose(() => peer.close());
  }
  return { origin, route, socket };
}
