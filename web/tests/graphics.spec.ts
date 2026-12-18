// A desktop in a real browser, with a local gateway that can show known pixels.
// These tests never open a connection to a machine.
import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';
import type { Page, WebSocketRoute } from '@playwright/test';
import { desktopSize } from '../src/session/graphics';
import { readRectangle } from '../src/session/wire';

declare const Buffer: { from(bytes: number[]): Uint8Array<ArrayBuffer> };

test('a smaller desktop keeps the proportions, including when the device scale is fractional', () => {
  expect(desktopSize(2552, 1274, 150, false)).toEqual({ width: 2552, height: 1274, scale: 150 });
  expect(desktopSize(2552, 1274, 150, true)).toEqual({ width: 1920, height: 958, scale: 100 });
  expect(desktopSize(1440, 900, 200, true)).toEqual({ width: 1440, height: 900, scale: 120 });
  expect(desktopSize(1440, 2560, 100, true)).toEqual({ width: 1080, height: 1920, scale: 100 });
  expect(desktopSize(800, 600, 100, true)).toEqual({ width: 800, height: 600, scale: 100 });
  expect(readRectangle(new Uint8Array([1, 0, 0, 0, 0, 0, 1, 0, 1, 4, 3]).buffer)).toBeNull();
});

async function desktop(page: Page, offer = true) {
  const machines = ['desk-01', 'desk-02', 'other'].map((name) => ({
    name, kind: 'windows', groups: [], address: '', programs: [], shell: null, collection: null,
    desktop: name === 'other' ? { over: 'vnc', port: 5900 } : { port: 3389 },
  }));
  await page.route('**/api/**', async (route) => {
    const { pathname, searchParams } = new URL(route.request().url());
    const ticket = searchParams.get('machine');
    const reply = (json: unknown) => route.fulfill({ json });
    switch (pathname) {
      case '/api/who': return reply({ set_up: true, signed_in: true, name: 'Alex Urban', initials: 'AU', contact: null });
      case '/api/machines': return reply({ machines });
      case '/api/favourites': return reply({ kept: false, favourites: [] });
      case '/api/sessions': return reply(ticket ? { ticket, session: ticket + '-session' } : { sessions: [] });
      case '/api/mcp': return reply({ enabled: false, grants: [] });
      default: return route.fulfill({ status: 404 });
    }
  });
  let connection: WebSocketRoute;
  const messages: Record<string, unknown>[] = [];
  const send = (message: object) => connection.send(JSON.stringify(message));
  const take = (key: string) => messages.filter((one) => key in one);
  const draw = (format: number, width: number, height: number, data: number[]) =>
    connection.send(Buffer.from([1, 0, 0, 0, 0, 0, width, 0, height, format, ...data]));
  await page.routeWebSocket('**/session', (socket) => {
    connection = socket;
    socket.onMessage((data) => {
      if (typeof data !== 'string') return;
      const said = JSON.parse(data);
      messages.push(said);
      if (said.ticket || said.sized) {
        const { width, height, scale } = said.sized ?? said;
        send({ desktop: { width: Math.floor(width * scale / 100) & ~3, height: Math.floor(height * scale / 100) } });
        if (offer) send({ graphics: true });
      } else if ('probe' in said) send({ probe: said.probe });
    });
  });
  const open = async (machine = 'desk-01') => {
    await page.goto('/machines/' + machine + '/desktop');
    await page.getByRole('button', { name: "open the session's bar" }).click();
  };
  return { open, send, draw, take };
}

test('performance mode resizes the live desktop, survives reload and applies to only this machine', async ({ page }) => {
  const host = await desktop(page);
  await page.setViewportSize({ width: 3840, height: 2160 });
  await host.open();
  const picture = page.getByRole('button', { name: 'picture' });
  const smaller = page.getByRole('switch', { name: 'performance mode' });
  expect(host.take('ticket')[0]).toMatchObject({ width: 3840, height: 2160 });
  expect(host.take('probe')).toHaveLength(0);
  await picture.click();
  await expect(smaller).not.toBeChecked();
  await smaller.press('Space');
  await expect(smaller).toBeChecked();
  await expect.poll(() => host.take('sized').at(-1)).toEqual({ sized: { width: 1920, height: 1080, scale: 100 } });
  await expect(page.locator('.figures')).toContainText('1920 × 1080');
  await expect(page.locator('.figures')).toContainText(/\d+ ms/);
  await expect(page.locator('.figures')).toContainText(/\d+ FPS/);
  await expect(page.locator('.figures')).toContainText('kbps');
  expect(host.take('ticket')).toHaveLength(1);
  const results = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa']).analyze();
  expect(results.violations.map((issue) => [issue.id, issue.nodes.map((node) => node.target)])).toEqual([]);
  await page.getByRole('switch', { name: 'keep figures on screen' }).press('Space');
  await page.keyboard.press('Escape');
  await expect(picture).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(page.locator('.figures.pinned')).toBeVisible();
  await expect(page.locator('canvas.screen')).toBeFocused();
  await page.setViewportSize({ width: 2552, height: 1274 });
  await expect.poll(() => host.take('sized').at(-1)).toEqual({ sized: { width: 1920, height: 958, scale: 100 } });
  await host.open();
  await picture.click();
  await expect(smaller).toBeChecked();
  expect(host.take('ticket').at(-1)).toMatchObject({ width: 1920, height: 958 });
  await host.open('desk-02');
  await picture.click();
  await expect(smaller).not.toBeChecked();
  expect(host.take('ticket').at(-1)).toMatchObject({ width: 2552, height: 1274 });
  const offered = host.take('graphics').length;
  await host.open('other');
  await expect(picture).toHaveCount(0);
  expect(host.take('graphics')).toHaveLength(offered);
});

test('an earlier gateway receives neither graphics negotiation nor a probe', async ({ page }) => {
  const host = await desktop(page, false);
  await host.open();
  await page.getByRole('button', { name: 'picture' }).click();
  await expect(page.locator('.figures')).toContainText('FPS');
  expect(host.take('graphics')).toHaveLength(0);
  expect(host.take('probe')).toHaveLength(0);
});

test('the browser draws the largest format in a batch, then falls back without reconnecting', async ({ page }) => {
  await page.addInitScript(() => { Object.defineProperty(window, 'VideoDecoder', { value: undefined }); });
  const host = await desktop(page);
  await host.open();
  await expect.poll(() => host.take('graphics')).toEqual([{ graphics: { jpeg: true, h264: false } }]);
  const pictures = await page.evaluate(async () => {
    const image = (width: number, type: string, colour: string) => {
      const canvas = document.createElement('canvas');
      canvas.width = width;
      canvas.height = 16;
      const context = canvas.getContext('2d')!;
      context.fillStyle = colour;
      context.fillRect(0, 0, width, 16);
      return Array.from(atob(canvas.toDataURL(type).split(',')[1]!), (one) => one.charCodeAt(0));
    };
    return { jpg: image(16, 'image/jpeg', 'red'), png: image(1, 'image/png', 'blue') };
  });
  host.draw(2, 16, 16, pictures.jpg);
  host.draw(1, 1, 16, pictures.png);
  host.send({ drawn: 1 });
  await expect.poll(() => host.take('seen')).toEqual([{ seen: 1 }]);
  expect(await page.locator('canvas.screen').evaluate((canvas: HTMLCanvasElement) => {
    const data = canvas.getContext('2d')!.getImageData(0, 0, 16, 1).data;
    return data[2]! > 200 && data[4]! > 200;
  })).toBe(true);
  await page.getByRole('button', { name: 'picture' }).click();
  await expect(page.locator('.figures')).toContainText('JPEG');
  host.draw(2, 16, 16, [1, 2, 3]);
  host.send({ drawn: 2 });
  await expect.poll(() => host.take('graphics').at(-1)).toEqual({ graphics: { jpeg: false, h264: false } });
  await expect.poll(() => host.take('seen').at(-1)).toEqual({ seen: 2 });
  expect(host.take('ticket')).toHaveLength(1);
});

test('WebCodecs paints an independent H.264 frame and downgrades on malformed video', async ({ page }) => {
  const host = await desktop(page);
  await host.open();
  await expect.poll(() => host.take('graphics').length).toBe(1);
  const supported = await page.evaluate(async () => {
    if (typeof VideoDecoder === 'undefined') return false;
    return (await VideoDecoder.isConfigSupported({ codec: 'avc1.42E034', hardwareAcceleration: 'prefer-hardware', optimizeForLatency: true })).supported;
  });
  test.skip(!supported, 'This browser offers no hardware H.264 decoder.');
  expect(host.take('graphics')[0]).toEqual({ graphics: { jpeg: true, h264: true } });
  // One synthetic solid red 64 × 64 baseline Annex B key frame with SPS and PPS.
  const key = '000000016742c034d90426c044000003000400000300083c60c9200000000168cb83cb20000001658884057c4628000b8cc700013a18e000360d2727275d75d75d75d75d75d780';
  host.draw(3, 64, 64, Array.from(key.match(/../g)!, (one) => parseInt(one, 16)));
  host.send({ drawn: 1 });
  await expect.poll(() => host.take('seen').at(-1)).toEqual({ seen: 1 });
  const red = await page.locator('canvas.screen').evaluate((canvas: HTMLCanvasElement) => canvas.getContext('2d')!.getImageData(0, 0, 1, 1).data[0]);
  expect(red).toBeGreaterThan(200);
  await page.getByRole('button', { name: 'picture' }).click();
  await expect(page.locator('.figures')).toContainText('H.264');
  host.draw(3, 64, 64, [1, 2, 3]);
  host.send({ drawn: 2 });
  await expect.poll(() => host.take('graphics').at(-1)).toEqual({ graphics: { jpeg: true, h264: false } });
  await expect.poll(() => host.take('seen').at(-1)).toEqual({ seen: 2 });
  expect(host.take('ticket')).toHaveLength(1);
});

test('a stalled decoder releases the drawing queue and a reconnect negotiates afresh', async ({ page }) => {
  await page.addInitScript(() => {
    class Stalled {
      static isConfigSupported() { return Promise.resolve({ supported: true }); }
      state = 'unconfigured';
      configure() { this.state = 'configured'; }
      decode() {}
      flush() { return new Promise(() => {}); }
      close() { this.state = 'closed'; }
    }
    Object.defineProperty(window, 'VideoDecoder', { value: Stalled });
    Object.defineProperty(window, 'EncodedVideoChunk', { value: class {} });
  });
  const host = await desktop(page);
  await host.open();
  const video = { graphics: { jpeg: true, h264: true } };
  const jpeg = { graphics: { jpeg: true, h264: false } };
  await expect.poll(() => host.take('graphics')).toEqual([video]);
  host.draw(3, 64, 64, [1]);
  host.send({ drawn: 1 });
  await expect.poll(() => host.take('graphics')).toEqual([video, jpeg]);
  await expect.poll(() => host.take('seen')).toEqual([{ seen: 1 }]);
  host.send({ ended: 'updating' });
  await expect.poll(() => host.take('graphics')).toEqual([video, jpeg, video]);
  expect(host.take('ticket')).toHaveLength(2);
});

test('a desktop bookmark waits for the machine before deciding what belongs in the bar', async ({ page }) => {
  const host = await desktop(page);
  let resume!: () => void;
  const lookup = new Promise<void>((resolve) => { resume = resolve; });
  await page.route('**/api/machines', async (route) => {
    await lookup;
    await route.fallback();
  });
  const requested = page.waitForRequest('**/api/machines');
  const open = host.open();
  await requested;
  expect(host.take('ticket')).toHaveLength(0);
  resume();
  await open;
  await page.getByRole('button', { name: 'picture' }).click();
  await expect(page.getByRole('switch', { name: 'performance mode' })).toBeVisible();
  expect(host.take('ticket')).toHaveLength(1);
});
