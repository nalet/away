import { test } from 'node:test';
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { readFileSync } from 'node:fs';
import { createServer } from 'node:https';
import { createServer as localServer, connect } from 'node:net';
import { createHash, createPrivateKey, X509Certificate } from 'node:crypto';
import { chromium } from 'playwright-core';
import { WebSocketServer } from 'ws';
import { frame, serve } from './viewer.js';
import { controller } from './pinned.js';
import { input } from './input.js';

const fixtures = name => readFileSync(new URL('../../crates/away-part/tests/fixtures/' + name, import.meta.url));
function server(handler) {
  const cert = new X509Certificate(fixtures('localhost.der'));
  const key = createPrivateKey({ format: 'der', type: 'pkcs8', key: fixtures('localhost.key.der') });
  const service = createServer({ cert: cert.toString(), key: key.export({ type: 'pkcs8', format: 'pem' }) }, handler);
  const pin = createHash('sha256').update(cert.raw).digest('hex');
  return { service, pin };
}
async function listen(t, service) {
  service.listen(0, '127.0.0.1');
  await once(service, 'listening');
  t.after(() => service.close());
  return service.address().port;
}

test('the controller pin is checked before HTTP and an off-origin URL is never followed', async t => {
  let requests = 0;
  const { service, pin } = server((_, response) => { requests++; response.end('ok'); });
  const port = await listen(t, service);
  const target = { host: '127.0.0.1', port, pin };
  const good = await controller(target);
  const bad = await controller({ ...target, pin: 'a'.repeat(64) });
  const route = url => ({
    request: () => ({ url: () => url, method: () => 'POST', allHeaders: () => ({}), postDataBuffer: () => Buffer.from('synthetic') }),
    abort: () => 'blocked', fulfill: ({ body }) => assert.equal(body.toString(), 'ok')
  });
  await assert.rejects(bad.route(route(good.origin)), /pin/);
  assert.equal(await good.route(route(good.origin.replace('127.0.0.1', 'elsewhere.invalid'))), 'blocked');
  assert.equal(requests, 0);
  await good.route(route(good.origin));
  assert.equal(requests, 1);
});

test('only framebuffer pixels cross the socket, with bounded dimensions', () => {
  assert.deepEqual([...frame(1, 1, Buffer.from([11, 22, 33, 255]))], [0, 0, 0, 9, 1, 0, 1, 0, 1, 11, 22, 33, 255]);
  assert.throws(() => frame(0, 0, Buffer.alloc(0)));
  assert.throws(() => frame(8193, 1, Buffer.alloc(8193 * 4)));
});
test('a pointer event cannot land on a controller toolbar', async () => {
  let moved = false;
  await assert.rejects(input({ evaluate: () => null, mouse: { move: () => { moved = true; } } }, [['button', 0, true, 16, 20]]), /outside/);
  assert.equal(moved, false);
});

const browserTest = {
  skip: !(process.env.AWAY_CHROMIUM || process.env.AWAY_CHROME_CHANNEL || process.env.AWAY_AMI_BROWSER === 'firefox'), timeout: 30000
};
const textbox = '<input id="kvm_textbox" type="text" style="opacity:0">';
const arrow = [['key', 75, true, true], ['key', 75, true, false]];

test('the controller cannot receive keys in a field that resembles the AMI keyboard sink', browserTest, async t => {
  const browser = process.env.AWAY_AMI_BROWSER === 'firefox' ? await (await import('./sandbox.js')).openFirefox() : await chromium.launch({
    channel: process.env.AWAY_CHROME_CHANNEL || undefined, executablePath: process.env.AWAY_CHROMIUM || undefined,
    headless: true, chromiumSandbox: true, proxy: { server: 'http://127.0.0.1:1' }
  });
  t.after(() => browser.close());
  const page = await browser.newPage({ offline: true, serviceWorkers: 'block' });
  const display = field => `<div><canvas id="kvm"></canvas>${field}</div>`;
  for (const [why, markup] of [
    ['ordinary field', display(textbox.replace('kvm_textbox', 'username'))],
    ['visible field', display(textbox.replace('opacity:0', 'opacity:1'))],
    ['read-only field', display(textbox.replace('<input', '<input readonly'))],
    ['password', display(textbox.replace('type="text"', 'type="password"'))],
    ['form', `<form>${display(textbox)}</form>`],
    ['form attribute', display(textbox.replace('<input', '<input form="login"')) + '<form id="login"></form>'],
    ['outside the canvas container', display('') + `<div>${textbox}</div>`],
    ['visible dialog', display(textbox) + '<div role="dialog">A controller dialog</div>'],
    ['covered canvas', display(textbox) + '<div style="position:fixed;inset:0">Overlay</div>'],
    ['duplicate canvas', display(textbox) + display('')],
    ['duplicate field', display(textbox + textbox)]
  ]) {
    await page.setContent(markup);
    const focused = await page.evaluate(() => {
      const field = document.querySelector('input');
      field.focus();
      window.events = [];
      document.onkeydown = document.onkeyup = e => window.events.push(e.type);
      return document.activeElement === field;
    });
    assert.equal(focused, true, why);
    await assert.rejects(input(page, arrow), /focus/, why);
    await assert.rejects(input(page, [['char', 97, true]]), /focus/, why);
    assert.deepEqual(await page.evaluate(() => window.events), [], why);
  }
});

test('a synthetic TLS controller sends video and receives balanced keyboard and pointer events', browserTest, async t => {
  const { service, pin } = server((req, res) => {
    res.writeHead(200, { 'Content-Type': 'text/html' });
    res.end(req.url === '/viewer' ? `
      <div><div><canvas width="32" height="16" id="kvm"></canvas></div>${textbox}</div>
      <script>
      const sock = new WebSocket('wss://' + location.host + '/stream', 'binary');
      sock.onmessage = () => {
        const context = document.querySelector('#kvm').getContext('2d');
        context.fillStyle = '#aa2200';
        context.fillRect(0, 0, 32, 16);
      }
      for (const type of ['keydown','keyup','mousedown','mouseup']) {
        document.addEventListener(type, e => {
          const sink = e.target.id === 'kvm_textbox' ? ':kvm_textbox' : '';
          sock.send(e.type + ':' + (e.code || e.button) + sink);
          // The viewer starts with focus on the body, then captures keys in its transparent field.
          if (type === 'mouseup') document.querySelector('#kvm_textbox').focus();
        });
      }
      </script>` : `
      <input id="userid"><input id="password" type="password">
      <button onclick="location.hash='dashboard'">Sign me in</button>
      <a href="#control">Remote Control</a>
      <button id="download" onclick="window.open('/viewer')">Launch H5Viewer</button>
      <a href="#login">Sign out</a>`);
  });
  const port = await listen(t, service);
  const wss = new WebSocketServer({ server: service });
  const events = [];
  const received = new Promise(resolve => wss.on('connection', peer => {
    peer.send(Buffer.from([1]));
    peer.once('close', resolve);
    peer.on('message', msg => { events.push(msg.toString()); if (events.length === 6) resolve(); });
  }));
  t.after(() => wss.close());
  let finished;
  const local = localServer(socket => { finished = serve(socket); });
  const address = await listen(t, local);
  const client = connect(address, '127.0.0.1');
  t.after(() => client.destroy());
  client.write(JSON.stringify({ host:'127.0.0.1', port, pin, username:'test', password:'only in this fixture' }) + '\n');
  let bytes = Buffer.alloc(0);
  for await (const part of client.iterator({ destroyOnReturn: false })) {
    bytes = Buffer.concat([bytes, part]);
    if (bytes.length >= 4 && bytes.length === 4 + bytes.readUInt32BE()) break;
  }
  assert.deepEqual([...bytes.subarray(4, 13)], [1, 0, 32, 0, 16, 0, 34, 170, 255]);
  client.write(JSON.stringify({ events: [['key', 28, false, true], ['key', 28, false, false],
    ['button', 0, true, 10, 6], ['button', 0, false, 10, 6], ...arrow] }) + '\n');
  await received;
  assert.deepEqual(events, ['keydown:Enter', 'keyup:Enter', 'mousedown:0', 'mouseup:0',
    'keydown:ArrowLeft:kvm_textbox', 'keyup:ArrowLeft:kvm_textbox']);
  client.end();
  await finished;
});
