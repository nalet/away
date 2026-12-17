// One isolated browser per Unix connection. No public listener, persistent
// profile, CDP port, browser navigation from the caller or controller HTML in Away.
import { chromium } from 'playwright-core';
import { createServer } from 'node:net';
import { chmodSync, rmSync } from 'node:fs';
import { once } from 'node:events';
import { setTimeout as delay } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { controller } from './pinned.js';
import { input } from './input.js';

async function* messages(stream) {
  let part = '';
  stream.setEncoding('utf8');
  for await (const chunk of stream.iterator({ destroyOnReturn: false })) {
    part += chunk;
    for (;;) {
      const end = part.indexOf('\n');
      if (end > 256 * 1024 || (end < 0 && part.length > 256 * 1024)) throw Error('size');
      if (end < 0) break;
      const message = JSON.parse(part.slice(0, end));
      part = part.slice(end + 1);
      yield message;
    }
  }
}

export function frame(width, height, pixels) {
  const count = width * height;
  if (width < 1 || height < 1 || width > 8192 || height > 8192 || count > 3840 * 2160 || pixels.length !== 4 * count) throw Error('size');
  const header = Buffer.alloc(9);
  header.writeUInt32BE(pixels.length + 5);
  header[4] = 1;
  header.writeUInt16BE(width, 5);
  header.writeUInt16BE(height, 7);
  return Buffer.concat([header, pixels]);
}

// Sample the framebuffer itself. This excludes the controller's menus,
// overlays, password forms and dialogs. Never accept a blank bootstrap canvas.
async function frames(viewer, stream, active) {
  const canvas = viewer.locator('canvas#kvm');
  await canvas.waitFor({ state: 'visible', timeout: 12000 });
  let sent = 0;
  while (stream.writable && !stream.destroyed) {
    if (active()) {
      const image = await canvas.evaluate(c => {
        const { width, height } = c;
        if (!width || !height || width > 8192 || height > 8192 || width * height > 3840 * 2160) throw Error('size');
        const pixels = c.getContext('2d').getImageData(0, 0, width, height).data;
        const words = new Uint32Array(pixels.buffer);
        const last = c.awayPixels;
        let different = !last || last.length !== words.length || c.awayWidth !== width;
        let opaque = false;
        for (let i = 0; i < words.length; ++i) {
          if (!different && words[i] !== last[i]) different = true;
          if (words[i] >>> 24) opaque = true;
        }
        if (!opaque || !different) return null;
        c.awayWidth = width;
        c.awayPixels = words.slice();
        for (let i = 0; i < pixels.length; i += 4) {
          const r = pixels[i];
          pixels[i] = pixels[i + 2];
          pixels[i + 2] = r;
          pixels[i + 3] = 255;
        }
        const bytes = new Uint8Array(pixels.buffer);
        return { width, height, data: bytes.toBase64() };
      });
      if (image || (sent && Date.now() - sent > 10000)) {
        const data = image ? frame(image.width, image.height, Buffer.from(image.data, 'base64')) : Buffer.from([0, 0, 0, 1, 2]);
        if (!stream.write(data)) await once(stream, 'drain');
        sent = Date.now();
      }
    }
    await delay(100);
  }
}

export async function serve(stream) {
  let browser, page, viewer;
  let failed = 6, healthy = false, stopped = false;
  const starting = setTimeout(() => stream.destroy(), 44000);
  stream.on('error', () => {});
  stream.once('close', () => { stopped = true; });
  try {
    const lines = messages(stream);
    const login = (await lines.next()).value;
    const target = await controller(login);
    browser = process.env.AWAY_AMI_BROWSER === 'firefox' ? await (await import('./sandbox.js')).openFirefox() : await chromium.launch({
      channel: process.env.AWAY_CHROME_CHANNEL || undefined,
      executablePath: process.env.AWAY_CHROMIUM || undefined,
      headless: true, chromiumSandbox: true,
      proxy: { server: 'http://127.0.0.1:1' },
      args: ['--proxy-bypass-list=<-loopback>', '--disable-background-networking', '--force-webrtc-ip-handling-policy=disable_non_proxied_udp']
    });
    if (stopped) return;
    const context = await browser.newContext({
      serviceWorkers: 'block', acceptDownloads: false, viewport: { width: 1920, height: 1200 }
    });
    await context.route('**/*', route => target.route(route).catch(error => {
      if (error.message === 'pin') failed = 3;
      return route.abort().catch(() => {});
    }));
    await context.routeWebSocket(/.*/, socket => target.socket(context, socket, () => {
      healthy = false;
      if (!stopped) stream.destroy();
    }, () => { healthy = true; }).catch(() => stream.destroy()));
    page = await context.newPage();
    page.setDefaultTimeout(10000);
    await page.goto(target.origin + '/#login', { waitUntil: 'domcontentloaded' });
    if (stopped) return;
    await page.locator('input#userid').fill(login.username);
    await page.locator('input#password').fill(login.password);
    login.password = '';
    failed = 4;
    await page.getByText('Sign me in', { exact: true }).click();
    await page.waitForURL(/#dashboard/);
    failed = 2;
    if (stopped) return;
    await page.locator('a:visible').filter({ hasText: /Remote Control/i }).first().click();
    const launch = page.locator('button#download:visible').filter({ hasText: /Launch H5Viewer/i });
    await launch.waitFor();
    if (stopped) return;
    failed = 5;
    const opening = context.waitForEvent('page', { timeout: 12000 });
    [viewer] = await Promise.all([opening, launch.click()]);
    viewer.setDefaultTimeout(3000);
    // Dismiss every viewer dialog, including any request to take another user's slot.
    viewer.on('dialog', d => {
      failed = 1;
      void d.dismiss().catch(() => {});
      if (stream.writable) stream.end(Buffer.from([0, 0, 0, 2, 3, failed]));
    });
    const writing = async () => {
      for await (const message of lines) {
        if (!healthy || stopped) break;
        await input(viewer, message.events);
      }
    };
    const reading = frames(viewer, stream, () => {
      if (healthy) clearTimeout(starting);
      return healthy && !stopped;
    });
    await Promise.race([reading, writing(), once(stream, 'close')]);
  } catch {
    // Vendor exceptions can contain credentials, URLs or pieces of a screen.
    if (stream.writable) stream.end(Buffer.from([0, 0, 0, 2, 3, failed]));
  } finally {
    stopped = true;
    clearTimeout(starting);
    if (stream.writable) stream.end();
    await viewer?.close().catch(() => {});
    if (page && !page.isClosed()) {
      try {
        page.once('dialog', d => d.accept().catch(() => {}));
        await page.locator('a:visible').filter({ hasText: /^\s*Sign out\s*$/i }).last().click({ timeout: 2500 });
        await page.waitForURL(/#login/, { timeout: 5000 });
      } catch { /* closing the isolated browser also drops its cookies */ }
    }
    await browser?.close().catch(() => {});
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const socket = '/run/away/console/kvm.sock';
  rmSync(socket, { force: true });
  const listener = createServer(stream => { void serve(stream).catch(() => stream.destroy()); });
  listener.maxConnections = 8;
  listener.listen(socket, () => chmodSync(socket, 0o660));
}
