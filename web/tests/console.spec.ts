// A local stand-in for the gateway. No test here reaches a controller or needs a password.
import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';
import type { Page, WebSocketRoute } from '@playwright/test';
import { SerialScreen, serialKey } from '../src/session/terminal';

const machine = 'build-01';
const kvm = machine + '-kvm';
const serial = machine + '-serial';
const path = '/machines/' + machine;
const consolePath = path + '/console';

type Options = {
  busy?: boolean;
  holdPicture?: boolean;
  readOnly?: boolean;
  oneChannel?: boolean;
  kvmUrl?: string;
  standing?: { client: string; machines: string[]; policy: string };
  eligible?: boolean;
  request?: { target: string; opening?: boolean; write?: boolean; program?: string };
  asks?: boolean;
};

async function standIn(page: Page, options: Options = {}) {
  const requests: string[] = [];
  const actions: string[] = [];
  const keys: number[][] = [];
  const received: string[] = [];
  const sockets = new Map<string, WebSocketRoute>();
  const request = options.request;
  const target = request?.target;
  const grant = {
    standing: options.eligible, id: 'grant-1', client: 'Atlas', machine: target, opening: !!request?.opening, write: !!request?.write,
    program: request?.program,
    channel: request?.program ? 'remoteapp' : target === serial ? 'serial' : target === kvm ? 'kvm' : 'rdp', state: 'pending',
    session: request?.opening ? undefined : target + '-session', expires: Math.floor(Date.now() / 1000) + 600,
  };
  const machines = (options.oneChannel ? [serial] : [kvm, serial]).map((name) => ({
    name, kind: 'linux', groups: ['Engineering'], address: '', programs: [], shell: null, collection: null,
    kvm_url: name === serial ? options.kvmUrl : undefined,
    console: machine, input: !options.readOnly, desktop: { over: name === kvm ? 'kvm' : 'serial', port: name === kvm ? 443 : 623 },
  }));
  const desktop = { name: 'desk-01', kind: 'windows', groups: [], address: '', programs: [], shell: null, collection: null, desktop: { port: 3389 } };
  await page.context().route('**/api/**', async (route) => {
    const call = route.request();
    const { pathname, searchParams } = new URL(call.url());
    const reply = (json: unknown) => route.fulfill({ json });
    if (call.method() === 'POST') expect(call.headers()['x-away']).toBe('1');
    switch (pathname) {
      case '/api/who': return reply({ set_up: true, signed_in: true, name: 'Alex Urban', initials: 'AU', contact: null });
      case '/api/machines': return reply({ machines: [...machines, desktop] });
      case '/api/favourites': return reply({ kept: false, favourites: [] });
      case '/api/sessions': {
        if (call.method() === 'GET') return reply({ sessions: [] });
        requests.push(searchParams.toString());
        const ticket = searchParams.get('machine');
        const session = ticket + '-session';
        if (searchParams.get('mcp') === grant.id) grant.session = session;
        return reply({ ticket, session });
      }
      case '/api/mcp': {
        if (call.method() === 'GET') return reply({ enabled: !!request || !!options.standing, standing: options.standing, grants: request && grant.state ? [grant] : [] });
        expect(searchParams.get('id')).toBe(grant.id);
        const action = searchParams.get('action')!;
        actions.push(action);
        if (action === 'write' || action === 'read') {
          expect(searchParams.get('seconds')).toBe('600');
          grant.write = action === 'write';
        }
        grant.state = ['stop', 'decline'].includes(action) ? '' : action === 'pause' ? 'paused'
          : action === 'write' || action === 'control' ? 'control' : 'reading';
        return reply({});
      }
      default: return route.fulfill({ status: 404 });
    }
  });
  await page.context().routeWebSocket('**/session', (socket) => {
    socket.onMessage((data) => {
      if (typeof data !== 'string') { keys.push(Array.from(data as Uint8Array)); return; }
      const { ticket, input } = JSON.parse(data);
      if (typeof input === 'string') received.push(input);
      if (!ticket) return;
      sockets.set(ticket, socket);
      if (options.asks) { socket.send(JSON.stringify({ asks: { again: false } })); return; }
      if (ticket === serial) {
        if (options.busy) {
          socket.send(JSON.stringify({ failed: { why: 'busy', step: 'reaching', details: '' } }));
          return;
        }
        socket.send(JSON.stringify({ serial: 'ready' }));
        socket.send(JSON.stringify({ output: '\x1b[32' }));
        socket.send(JSON.stringify({ output: 'mConnected\x1b[0m\r\nDebian GNU/Linux 13 build-01 ttyS0\r\n\r\nbuild-01 login: ' }));
      } else {
        socket.send(JSON.stringify({ desktop: { width: 1024, height: 768 } }));
        if (!options.holdPicture) socket.send(JSON.stringify({ drawn: 1 }));
      }
    });
  });
  return { requests, actions, keys, grant, received, sockets, send: (ticket: string, data: object) => sockets.get(ticket)!.send(JSON.stringify(data)) };
}

async function accessible(page: Page) {
  const results = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa']).analyze();
  expect(results.violations.map((issue) => [issue.id, issue.nodes.map((node) => node.target)])).toEqual([]);
}

test('one machine, independent tickets, a single deliberate input target and no fallback on disconnect', async ({ page }) => {
  const host = await standIn(page, { holdPicture: true });
  await page.goto('/machines');
  await page.getByRole('link', { name: /^build-01/ }).click();
  await expect(page).toHaveURL(path);
  await page.getByRole('link', { name: 'side by side' }).click();
  await expect(page.getByText('Waiting for a current picture…')).toBeVisible();
  await expect(page.getByText('Connected')).toBeVisible();
  await expect(page.locator('#area-serial')).toContainText('build-01 login:');
  const focus = page.locator('.channel-focus');
  await expect(focus.first()).toBeDisabled();
  host.send(kvm, { drawn: 1 });
  await expect(focus.first()).toBeEnabled();
  await page.keyboard.press('x');
  await focus.last().click();
  await page.keyboard.type('abc');
  await page.keyboard.press('ArrowDown');
  await expect.poll(() => host.received.join('')).toBe('abc\x1b[B');
  expect(host.keys).toEqual([]);
  await accessible(page);
  await page.getByRole('textbox').evaluate((field) => {
    const clipboardData = new DataTransfer();
    clipboardData.setData('text/plain', 'one\ntwo');
    field.dispatchEvent(new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }));
  });
  await expect(page.getByRole('alert')).toContainText('Paste one line');
  await focus.first().click();
  await expect(page.locator('canvas.screen')).toBeFocused();
  await page.keyboard.press('x');
  await expect.poll(() => host.keys.filter((keys) => keys[0] === 4).length).toBeGreaterThan(0);
  await page.locator('canvas.screen').click();
  // The centre of a fitted picture still maps to its native midpoint.
  await expect.poll(() => host.keys.some((packet) => packet[5] === 2 && packet[7] === 0)).toBe(true);
  const press = host.keys.find((packet) => packet[5] === 2 && packet[7] === 1)!;
  expect(Math.abs((press[8]! * 256 + press[9]!) - 512)).toBeLessThanOrEqual(1);
  expect(Math.abs((press[10]! * 256 + press[11]!) - 384)).toBeLessThanOrEqual(1);
  const before = host.keys.length;
  host.send(kvm, { ended: 'ended' });
  await expect(page.getByText(/This connection ended/)).toBeVisible();
  await page.keyboard.press('z');
  expect(host.keys).toHaveLength(before);
  expect(host.received.join('')).toBe('abc\x1b[B');
  expect(host.requests.sort()).toEqual(['machine=' + kvm, 'machine=' + serial]);
});

test('busy serial retries only its own connection and a phone switches views without opening either again', async ({ page }) => {
  const options = { busy: true };
  const host = await standIn(page, options);
  await page.goto(consolePath);
  await expect(page.getByText(/busy or at its session limit/)).toBeVisible();
  await expect(page.locator('canvas.screen')).toBeVisible();
  options.busy = false;
  await page.getByRole('button', { name: 'try again' }).click();
  await expect(page.locator('.serial-rows')).toContainText('login:');
  await page.setViewportSize({ width: 375, height: 720 });
  await expect(page.locator('.serial-rows')).toBeHidden();
  await page.getByRole('group', { name: 'console views' }).getByRole('button', { name: 'serial' }).click();
  await expect(page.locator('.serial-rows')).toBeVisible();
  await expect(page.locator('canvas.screen')).toBeHidden();
  await page.getByRole('button', { name: 'Enter', exact: true }).click();
  await expect.poll(() => host.received).toEqual(['\r']);
  expect(host.requests.sort()).toEqual(['machine=' + kvm, 'machine=' + serial, 'machine=' + serial]);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(375);
  await accessible(page);
});

test('a direct KVM link opens only the configured controller in a separate tab and leaves serial in Away', async ({ page, context }) => {
  const kvmUrl = 'https://panel.example/#remote_control';
  const host = await standIn(page, { oneChannel: true, kvmUrl });
  // This tab is a local stand-in too. No request reaches a controller.
  await context.route('https://panel.example/**', (route) =>
    route.fulfill({ contentType: 'text/html', body: '<title>Controller</title>' }));
  await page.goto(path);
  const link = page.getByRole('link', { name: 'Open KVM in browser' });
  await expect(link).toHaveAttribute('href', kvmUrl);
  await expect(link).toHaveAttribute('target', '_blank');
  await expect(link).toHaveAttribute('rel', 'noopener noreferrer');
  await expect(link).toHaveAccessibleDescription(/panel\.example.*new tab/);
  await expect(page.getByRole('link', { name: 'side by side' })).toHaveCount(0);
  await accessible(page);
  const opened = context.waitForEvent('page');
  await link.click();
  const tab = await opened;
  await expect(tab).toHaveTitle('Controller');
  await expect(tab).toHaveURL(kvmUrl);
  expect(await tab.evaluate(() => [window.opener === null, document.referrer])).toEqual([true, '']);
  await tab.close();
  await expect(page).toHaveURL(path);
  expect(host.requests).toEqual([]);
  expect(host.actions).toEqual([]);
  await page.getByRole('link', { name: 'serial' }).click();
  await expect(page.locator('.serial-rows')).toContainText('login:');
  expect(host.requests).toEqual(['machine=' + serial]);
});

test('a non-origin value from the catalog can never become a KVM link', async ({ page }) => {
  await standIn(page, { oneChannel: true, kvmUrl: 'https://viewer@panel.example/console?token=example' });
  await page.goto(path);
  await expect(page.getByRole('link', { name: 'serial' })).toBeVisible();
  await expect(page.getByRole('link', { name: 'Open KVM in browser' })).toHaveCount(0);
});

test('a single authorised read-only channel offers no keyboard, no controller prompt and no other lane', async ({ page }) => {
  const host = await standIn(page, { oneChannel: true, readOnly: true });
  await page.goto(path);
  await expect(page.getByRole('link', { name: 'side by side' })).toHaveCount(0);
  await expect(page.getByRole('link', { name: /KVM/ })).toHaveCount(0);
  await page.getByRole('link', { name: 'serial' }).click();
  await expect(page.getByText('read only')).toBeVisible();
  await expect(page.locator('.channel-focus')).toBeDisabled();
  await expect(page.locator('textarea, input')).toHaveCount(0);
  host.send(serial, { output: '\r\n\x1b]52;c;secret\x07<img src=x>\x1b[6n' });
  await expect(page.locator('.serial-rows')).toContainText('<img src=x>');
  await expect(page.locator('.serial-rows')).not.toContainText('secret');
  await expect(page.locator('.serial-rows img')).toHaveCount(0);
  await page.keyboard.press('Enter');
  expect(host.received).toEqual([]);
  await page.goto(consolePath + '/kvm');
  await expect(page.getByText('This console is unavailable.')).toBeVisible();
  expect(host.requests).toEqual(['machine=' + serial]);
});

test('approve Read and Write on serial, take back control from KVM, then pause, resume and stop', async ({ page }) => {
  const host = await standIn(page, { request: { target: serial, write: true } });
  await page.goto(consolePath);
  await expect(page.locator('.serial-rows')).toContainText('login:');
  await page.getByRole('button', { name: 'review' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('Serial');
  await expect(dialog).toContainText('Alex Urban');
  await expect(dialog).toContainText('Atlas');
  await expect(dialog).toContainText('build-01-serial-session');
  await expect(dialog.getByRole('checkbox', { name: /Write/ })).not.toBeChecked();
  await dialog.getByRole('checkbox', { name: /Write/ }).check();
  await accessible(page);
  await page.getByRole('button', { name: 'allow and give control' }).click();
  await expect(page.getByText('Atlas has control')).toBeVisible();
  await expect(page.locator('textarea')).toHaveCount(0);
  await page.locator('.channel-focus').first().click();
  await expect(page.locator('canvas.screen')).toBeFocused();
  await expect(page.getByText(/MCP · reading/)).toBeVisible();
  await page.getByRole('button', { name: 'give control' }).click();
  await page.getByRole('button', { name: 'take back control' }).click();
  await page.getByRole('button', { name: 'pause sharing' }).click();
  await page.getByRole('button', { name: 'resume sharing' }).click();
  await page.getByRole('button', { name: 'stop sharing' }).click();
  await expect(page.locator('.sharing')).toHaveCount(0);
  expect(host.actions).toEqual(['write', 'takeover', 'control', 'takeover', 'pause', 'resume', 'stop']);
  expect(host.requests).toHaveLength(2);
});

test('a Read request joins an existing desktop without relaunching it or offering Write', async ({ page }) => {
  const host = await standIn(page, { request: { target: 'desk-01' } });
  await page.goto('/machines/desk-01/desktop');
  await expect(page.locator('canvas.screen')).toBeVisible();
  await page.getByRole('button', { name: 'review' }).click();
  await expect(page.getByRole('checkbox', { name: /Write/ })).toHaveCount(0);
  await page.getByRole('button', { name: 'allow read only' }).click();
  await expect(page.getByText(/MCP · reading/)).toBeVisible();
  await expect(page.getByRole('button', { name: 'give control' })).toHaveCount(0);
  expect(host.actions).toEqual(['read']);
  expect(host.requests).toEqual(['machine=desk-01']);
});

test('a new MCP opening needs Write and a one-time explicit approval specific to that machine and channel', async ({ page }) => {
  const host = await standIn(page, { request: { target: serial, opening: true, write: true } });
  await page.goto('/machines');
  await page.getByRole('button', { name: 'review' }).click();
  const launch = page.getByRole('button', { name: 'open and give control' });
  await expect(launch).toBeDisabled();
  await page.getByRole('checkbox', { name: /Write/ }).check();
  expect(host.requests).toEqual([]);
  await launch.click();
  await expect(page).toHaveURL(consolePath + '/serial');
  await expect(page.locator('.serial-rows')).toContainText('login:');
  await expect(page.getByText('Atlas has control')).toBeVisible();
  expect(host.actions).toEqual(['write']);
  expect(host.requests).toEqual(['machine=' + serial + '&mcp=grant-1']);
  await page.reload();
  await expect(page.locator('.serial-rows')).toContainText('login:');
  expect(host.requests.at(-1)).toBe('machine=' + serial);
});

test('a new program grant names its program and opens it just once', async ({ page }) => {
  const host = await standIn(page, { request: { target: 'desk-01', program: 'Clock', opening: true, write: true } });
  await page.goto('/machines');
  await page.getByRole('button', { name: 'review' }).click();
  await expect(page.getByRole('dialog')).toContainText('Clock');
  await page.getByRole('checkbox', { name: /Write/ }).check();
  await page.getByRole('button', { name: 'open and give control' }).click();
  await expect(page).toHaveURL('/machines/desk-01/apps');
  await expect(page.getByRole('button', { name: 'take back control' })).toBeVisible();
  expect(host.requests).toEqual(['machine=desk-01&program=Clock&mcp=grant-1']);
  expect(host.actions).toEqual(['write']);
});

test('neither channel can ask the browser for controller credentials', async ({ page }) => {
  await standIn(page, { asks: true });
  await page.goto(consolePath);
  await expect(page.getByText('This console is unavailable.')).toHaveCount(2);
  await expect(page.locator('input, textarea')).toHaveCount(0);
});

test('a read-only screen ignores pointer, key and wheel input even if the canvas gets focus', async ({ page }) => {
  const host = await standIn(page, { readOnly: true });
  await page.goto(consolePath + '/kvm');
  await expect(page.getByText('read only')).toBeVisible();
  const canvas = page.locator('canvas.screen');
  await canvas.click();
  await page.mouse.wheel(0, 200);
  await canvas.press('Enter');
  await page.getByRole('button', { name: 'leave console' }).click();
  await expect(page).toHaveURL(path);
  expect(host.keys).toEqual([]);
});

const offer = () => ({ client: 'Atlas', machines: [serial, 'build-02-serial'], policy: 'opaque-fingerprint' });

async function allowSerial(page: Page) {
  await page.goto('/sessions');
  await page.getByRole('button', { name: 'Serial approvals' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('Atlas');
  await expect(dialog).toContainText('build-02-serial');
  await expect(dialog).toContainText('until revoked');
  await expect(dialog).not.toContainText('opaque-fingerprint');
  await dialog.getByRole('button', { name: 'Allow on this browser' }).click();
  await expect(page.getByRole('button', { name: 'Revoke serial access' })).toBeVisible();
}

test('standing serial control needs explicit consent, survives reload and can be revoked from the console', async ({ page }) => {
  const host = await standIn(page, { standing: offer(), eligible: true, request: { target: serial, opening: true, write: true } });
  await page.goto('/sessions');
  await expect(page.getByText(/automatic serial access off/)).toBeVisible();
  await page.getByRole('button', { name: 'Serial approvals' }).click();
  await accessible(page);
  await page.getByRole('button', { name: 'cancel' }).click();
  expect(host.actions).toEqual([]);
  expect(host.requests).toEqual([]);
  host.grant.state = '';
  await allowSerial(page);
  expect(await page.evaluate(() => Object.entries(localStorage))).toEqual([['away.serial.approval', 'opaque-fingerprint']]);
  host.grant.state = 'pending';
  await page.reload();
  await expect(page).toHaveURL(consolePath + '/serial');
  await expect(page.getByText('Atlas has control')).toBeVisible();
  await expect(page.getByText(/until revoked/)).toBeVisible();
  await accessible(page);
  expect(host.requests).toEqual(['machine=' + serial + '&mcp=grant-1']);
  await page.getByRole('button', { name: 'take back control' }).click();
  await expect(page.getByText(/MCP · reading/)).toBeVisible();
  await page.getByRole('button', { name: 'pause sharing' }).click();
  await expect(page.getByText(/sharing paused/)).toBeVisible();
  await page.getByRole('button', { name: 'Revoke serial access' }).click();
  await expect(page.locator('.sharing')).toHaveCount(0);
  await expect(page.locator('.serial-rows')).toContainText('login:');
  expect(host.actions).toEqual(['write', 'takeover', 'pause', 'stop']);
  expect(await page.evaluate(() => localStorage.length)).toBe(0);
});

test('two tabs with standing approval answer a matching Read request only once', async ({ page, context }) => {
  const host = await standIn(page, { standing: offer(), eligible: true, request: { target: serial } });
  host.grant.state = '';
  const second = await context.newPage();
  await second.goto('/sessions');
  await expect(second.getByText(/automatic serial access off/)).toBeVisible();
  await allowSerial(page);
  await expect(second.getByText(/until revoked/)).toBeVisible();
  host.grant.state = 'pending';
  await Promise.all([page.reload(), second.reload()]);
  for (const tab of [page, second]) await expect(tab.getByText(/MCP · reading/)).toBeVisible();
  expect(host.actions).toEqual(['read']);
  expect(host.requests).toEqual([]);
  await second.getByRole('button', { name: 'Revoke serial access' }).click();
  await expect(page.getByText(/automatic serial access off/)).toBeVisible();
  await expect.poll(() => host.actions).toEqual(['read', 'stop']);
});

test('a standing opening waits for a free tab and a changed policy requires fresh consent', async ({ page }) => {
  const standing = offer();
  const host = await standIn(page, { standing, eligible: true, request: { target: serial, opening: true, write: true } });
  host.grant.state = '';
  await allowSerial(page);
  host.grant.state = 'pending';
  await page.goto(consolePath + '/kvm');
  await expect(page.locator('canvas.screen')).toBeVisible();
  await expect(page.getByRole('button', { name: 'review' })).toBeVisible();
  expect(host.actions).toEqual([]);
  expect(host.requests).toEqual(['machine=' + kvm]);
  standing.policy = 'changed-fingerprint';
  await page.goto('/sessions');
  await expect(page.getByText(/automatic serial access off/)).toBeVisible();
  expect(host.actions).toEqual([]);
});

test('a different conversation cannot use a browser approval for the same client and serial target', async ({ page }) => {
  const host = await standIn(page, { standing: offer(), request: { target: serial, write: true } });
  await allowSerial(page);
  await page.reload();
  await expect(page.getByText(/until revoked/)).toBeVisible();
  await expect(page.getByText(/MCP · waiting for approval/)).toBeVisible();
  await page.getByRole('button', { name: 'Revoke serial access' }).click();
  await expect(page.getByText(/automatic serial access off/)).toBeVisible();
  expect(host.actions).toEqual([]);
});

test('serial output is bounded, parses partial escapes and never treats terminal commands as browser actions', () => {
  const screen = new SerialScreen();
  screen.write('hello\r\n\x1b[3');
  screen.write('2mworld\x1b[0m\r\n\x1b]52;c;long');
  screen.write(' string\x1b\\prompt');
  expect(screen.view().rows[1]).toEqual([{ tone: 2, text: 'world' }]);
  expect(screen.view().rows[2]![0]!.text).toBe('prompt');
  screen.write('\r\x1b[Knew');
  expect(screen.view().rows[2]![0]!.text).toBe('new');
  screen.write('long\r\n'.repeat(1000));
  expect(screen.view().history.split('\n').length).toBeLessThanOrEqual(500);
  expect(serialKey('c', true, false, false)).toBe('\x03');
  expect(serialKey('ArrowRight', false, false, true)).toBe('\x1bOC');
});
