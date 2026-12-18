// Getting in and the frame, as a person meets them in a browser.
import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';
import type { Locator, Page, Request } from '@playwright/test';

import { readFileSync, writeFileSync } from 'node:fs';

import { AWAY, AWAY_THAT_KEEPS, AWAY_WITHOUT_SERVICE, DATABASE, FARM, FILES, SIGN_IN_SERVICE } from '../playwright.config';

// Tells the stand-in for the sign-in service how to behave from now on.
async function service(told: Record<string, string>) {
  const answer = await fetch(`${SIGN_IN_SERVICE}/stand-in?${new URLSearchParams(told)}`, { method: 'POST' });
  expect(answer.ok).toBe(true);
}

// What the browser asked for while a test ran, and what it wrote to its console.
function watch(page: Page) {
  const asked: Request[] = [];
  const complaints: string[] = [];
  page.on('request', (request) => asked.push(request));
  page.on('console', (message) => {
    if (message.type() === 'error' || message.type() === 'warning') complaints.push(message.text());
  });
  page.on('pageerror', (error) => complaints.push(error.message));
  return { asked, complaints };
}

// The rules a page has to meet: WCAG 2.2, levels A and AA.
async function accessible(page: Page) {
  const found = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa']).analyze();
  expect(found.violations.map((violation) => `${violation.id}: ${violation.help} (${violation.nodes.length})`)).toEqual([]);
}

// How a rail marks what is current: a bar in the design system's blue, on the line between
// the rail and what is beside it, as high as the icon's square, and no lighter square, which
// is the pointer's.
async function marked(rail: Locator, current: Locator) {
  const edge = await rail.evaluate((element) => element.getBoundingClientRect().right);
  const mark = await current.evaluate((element) => {
    const [its, bar, box] = [getComputedStyle(element), getComputedStyle(element, '::after'), element.getBoundingClientRect()];
    return { ground: its.backgroundColor, right: box.right - parseFloat(bar.right), width: bar.width, high: parseFloat(bar.height) === box.height, colour: bar.backgroundColor };
  });
  expect(mark).toEqual({ ground: 'rgba(0, 0, 0, 0)', right: edge, width: '2px', high: true, colour: 'rgb(88, 166, 255)' });
}

// What has the keyboard's focus, by its name.
function focused(page: Page) {
  return page.evaluate(() => {
    const element = document.activeElement;
    return element?.getAttribute('aria-label') ?? element?.textContent?.trim() ?? '';
  });
}

test.beforeEach(async () => {
  await service({ reset: 'true' });
});

test('someone who opens Away is signed in and sees the frame, and the pages load nothing from outside', async ({ page }) => {
  const { asked, complaints } = watch(page);
  const first = await page.goto('/');
  await expect(page).toHaveURL(`${AWAY}/`);
  await expect(page).toHaveTitle('home · away');
  await expect(page.getByRole('banner').getByRole('link', { name: 'away, home' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Alex Urban, your account' }).locator('.av')).toHaveText('AU');
  const rail = page.getByRole('navigation', { name: 'views' });
  await expect(rail.getByRole('link')).toHaveCount(6);
  await expect(rail.getByRole('link', { name: 'home' })).toHaveAttribute('aria-current', 'page');
  await page.mouse.move(640, 600);
  await marked(rail, rail.getByRole('link', { name: 'home' }));
  await expect(page.getByRole('heading', { level: 1, name: 'home' })).toBeAttached();
  await expect(page.getByRole('heading', { level: 2, name: 'engineering 3' })).toBeVisible();

  // the page comes with the rule that lets a browser load Away's own files, and nothing else
  expect(first?.headers()['content-security-policy']).toBe(
    "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self' blob:; connect-src 'self'; " +
      "base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
  );
  // the browser went to the sign-in service to sign in, and for nothing else; everything
  // a page loaded came from Away
  const elsewhere = asked.filter((request) => !request.url().startsWith(`${AWAY}/`));
  expect(elsewhere.length).toBeGreaterThan(0);
  for (const request of elsewhere) {
    expect(request.url().startsWith(`${SIGN_IN_SERVICE}/authorize?`)).toBe(true);
    expect(request.isNavigationRequest()).toBe(true);
  }
  expect(asked.some((request) => request.resourceType() === 'font')).toBe(true);
  expect(complaints).toEqual([]);
  await accessible(page);
});

test('a link to a page of Away leads there after signing in', async ({ page }) => {
  await page.goto('/settings');
  await expect(page).toHaveURL(`${AWAY}/settings`);
  await expect(page).toHaveTitle('settings · away');
  await expect(page.getByRole('heading', { level: 1, name: 'settings' })).toBeVisible();
  const account = page.getByRole('region', { name: 'account' });
  await expect(account).toContainText('Alex Urban');
  await expect(account).toContainText('alex.urban@example.com');
  await expect(page.getByText('Questions go to it-help@example.com.')).toBeVisible();
  const about = page.getByRole('region', { name: 'about' });
  await expect(about.getByRole('link', { name: /^About Away/ })).toHaveAttribute('href', '/settings/about');
  await expect(about).toContainText(/Version \d+\.\d+\.\d+, its source and its licences\./);
  await accessible(page);
});

test('Away says which version runs, under which licence, and what it is built from', async ({ page }) => {
  const { asked, complaints } = watch(page);
  await page.goto('/settings');
  await page.getByRole('link', { name: /^About Away/ }).click();
  await expect(page).toHaveURL(`${AWAY}/settings/about`);
  await expect(page).toHaveTitle('about away · away');
  await expect(page.getByRole('heading', { level: 1, name: 'about away' })).toBeVisible();
  // it is a page of the settings, which stay the view one is in
  await expect(page.getByRole('navigation', { name: 'views' }).getByRole('link', { name: 'settings' })).toHaveAttribute('aria-current', 'page');

  const itself = page.getByRole('region', { name: 'this away' });
  await expect(itself).toContainText(/Version\s*\d+\.\d+\.\d+/);
  await expect(itself).toContainText('Mozilla Public License 2.0');
  await expect(itself.getByRole('link', { name: 'its text' })).toHaveAttribute('href', '/licence.txt');
  await expect(itself.getByRole('link', { name: 'How to report it in private' })).toHaveAttribute('href', /^https:\/\/.+\/security\/policy$/);
  await expect(itself).toContainText('This Away asks nobody outside for anything: no fonts, no scripts, no statistics and no checks for updates.');
  // the licence's text comes from Away itself
  expect(await page.evaluate(() => fetch('/licence.txt').then((answer) => answer.text()))).toMatch(/^Mozilla Public License Version 2\.0/);

  // every part, with its version and its licence
  const parts = page.locator('section[aria-labelledby="built-from"]');
  await expect(parts.getByRole('heading', { level: 2, name: 'what it is built from' })).toBeVisible();
  await expect(parts.getByRole('status')).toHaveText(/^\d+ parts$/);
  const all = Number(((await parts.getByRole('status').textContent()) ?? '').split(' ')[0]);
  expect(all).toBeGreaterThan(20);
  const rows = parts.getByRole('table', { name: 'what it is built from' }).getByRole('row');
  await expect(rows).toHaveCount(all + 1);
  await expect(rows.nth(0)).toHaveText(/part\s*version\s*licence/);
  await expect(parts.getByRole('row', { name: /^rustls \d/ })).toContainText('Apache-2.0 or ISC or MIT');

  // found by a name or by a licence, with the keyboard alone
  const find = parts.getByRole('searchbox', { name: 'find a part…' });
  await find.focus();
  await page.keyboard.type('ofl');
  await expect(parts.getByRole('status')).toHaveText(`2 of ${all} parts`);
  await expect(rows).toHaveCount(3);
  await find.fill('no such part');
  await expect(parts).toContainText('No part has that in its name or its licence.');
  await accessible(page);
  await find.fill('');
  await expect(rows).toHaveCount(all + 1);

  // nothing was loaded from outside, and nothing went wrong
  expect(asked.filter((request) => !request.url().startsWith(`${AWAY}/`) && !request.url().startsWith(`${SIGN_IN_SERVICE}/authorize?`))).toEqual([]);
  expect(complaints).toEqual([]);
  await accessible(page);

  // on a phone the page is one column, and nothing is wider than the screen
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(itself).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  await accessible(page);
  await page.setViewportSize({ width: 1280, height: 800 });

  // and back to the settings, with the keyboard
  await page.getByRole('main').getByRole('link', { name: 'settings' }).focus();
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(`${AWAY}/settings`);
  await page.goBack();
  await expect(page).toHaveTitle('about away · away');
});

test('what Away is built from is said only to those who are signed in', async ({ request }) => {
  const refused = await request.get(`${AWAY}/api/built-from`);
  expect(refused.status()).toBe(401);
  expect((await request.get(`${AWAY}/licence.txt`)).status()).toBe(200);
});

// The tiles of a group on home: each machine's name and what it is.
async function tiles(page: Page, group: string) {
  const section = page.locator('section.grp').filter({ has: page.getByRole('heading', { level: 2, name: group }) });
  return section.getByRole('link').evaluateAll((links) => links.map((link) => [link.querySelector('.name')?.textContent, link.querySelector('.sub')?.textContent]));
}

test('home shows the machines a rule gives, in their groups, and a person sees no others', async ({ page }) => {
  const { complaints } = watch(page);
  await page.goto('/');
  // an administrator of the tests is in staff and in away-admins: both rules give
  await expect(page.locator('section.grp h2')).toHaveText(['engineering 3', 'design 1', 'finance 6', 'other machines 1']);
  expect(await tiles(page, 'engineering 3')).toEqual([
    ['build-01', 'shell'],
    ['build-02', 'shell'],
    ['dev-linux-03', 'Linux desktop, shell'],
  ]);
  // the machines first, and then every program as an entry of its own
  expect(await tiles(page, 'finance 6')).toEqual([
    ['fin-app-02', 'Windows desktop, 4 programs'],
    ['hr-app-01', 'Windows desktop'],
    ['Ledger', 'program on fin-app-02'],
    ['Payroll', 'program on fin-app-02'],
    ['Reports', 'program on fin-app-02'],
    ['Mail', 'program on fin-app-02'],
  ]);
  // a program that the files give an icon shows it, as a picture that Away itself serves
  const icon = page.getByRole('link', { name: /^Ledger/ }).locator('img.icon');
  await expect(icon).toHaveAttribute('src', /^\/api\/icons\/[0-9a-f]{32}\.png$/);
  expect(await icon.evaluate((picture: HTMLImageElement) => picture.complete && picture.naturalWidth)).toBe(32);
  await expect(page.getByRole('link', { name: /^Payroll/ }).locator('img')).toHaveCount(0);
  await expect(page.getByRole('link', { name: /^Payroll/ }).locator('svg')).toHaveCount(1);
  // a program is opened by a click on it: its address names its machine and itself
  await expect(page.getByRole('link', { name: /^Ledger/ })).toHaveAttribute('href', '/machines/fin-app-02/programs/Ledger');
  expect(await tiles(page, 'design 1')).toEqual([['mac-design-01', 'Mac desktop']]);
  expect(await tiles(page, 'other machines 1')).toEqual([['Desktops', 'Windows desktop']]);
  expect(complaints).toEqual([]);
  await accessible(page);

  // someone who is in staff alone: what the one rule gives
  await service({ person: 'person' });
  await page.goto('/sign-in?to=/');
  await expect(page.getByRole('button', { name: 'Robin Meyer, your account' })).toBeVisible();
  await expect(page.locator('section.grp h2')).toHaveText(['finance 6', 'other machines 1']);
  await expect(page.getByRole('link', { name: /build-01/ })).toHaveCount(0);
  // and a machine that no rule gives them is not there for them, by its address either
  await page.goto('/machines/build-01');
  await expect(page.getByRole('heading', { name: 'no machine of that name for you' })).toBeVisible();
  await expect(page.getByText("It doesn't exist, or no rule gives it to you.")).toBeVisible();
  await accessible(page);
  await page.getByRole('link', { name: 'go home' }).click();
  await expect(page).toHaveTitle('home · away');
});

test('a machine is found by its name, its address or its group, and a program by its name', async ({ page }) => {
  await page.goto('/');
  const find = page.getByRole('searchbox', { name: 'find a machine or a program…' });
  const shown = () => page.locator('a.m .name').allTextContents();
  await find.focus();
  await page.keyboard.type('BUILD');
  expect(await shown()).toEqual(['build-01', 'build-02']);
  // a group's name finds its machines
  await find.fill('finance');
  expect(await shown()).toEqual(['fin-app-02', 'hr-app-01', 'Ledger', 'Payroll', 'Reports', 'Mail']);
  await expect(page.locator('section.grp h2')).toHaveText(['finance 6']);
  // a program is found by its own name
  await find.fill('ledg');
  expect(await shown()).toEqual(['Ledger']);
  // and an address its machine
  await find.fill('farm.corp');
  expect(await shown()).toEqual(['Desktops']);
  await find.fill('xyz');
  await expect(page.getByRole('status')).toContainText('Nothing matches “xyz”.');
  await expect(page.getByRole('status')).toContainText('The search looks at the names, the addresses and the groups of the machines you can reach, and at the names of their programs.');
  await accessible(page);
  await find.fill('');
  expect((await shown()).length).toBe(11);
});

test('a native desktop uses its existing tile and a bookmark opens the same instructions', async ({ page }) => {
  const { asked } = watch(page);
  const sockets: string[] = [];
  page.on('websocket', (socket) => sockets.push(socket.url()));
  // Keep the command out of the shared clipboard used by other browser tests.
  await page.addInitScript(() => {
    let copied = '';
    Object.defineProperty(navigator, 'clipboard', {
      value: {
        writeText: async (text: string) => { copied = text; },
        readText: async () => copied,
      },
    });
  });
  const command = 'mstsc.exe /restrictedAdmin /v:hr-app-01.corp.example:3390';
  await page.route('**/api/machines', async (route) => {
    const response = await route.fetch();
    const catalog = (await response.json()) as { machines: { name: string; native_rdp?: string }[] };
    const machine = catalog.machines.find((one) => one.name === 'hr-app-01');
    expect(machine).toBeDefined();
    if (machine) machine.native_rdp = command;
    await route.fulfill({ response, json: catalog });
  });

  await page.goto('/');
  await expect(page.getByRole('link', { name: /^Desktops/ })).toHaveAttribute('href', '/machines/Desktops/desktop');
  await expect(page.getByRole('link', { name: /^Ledger/ })).toHaveAttribute('href', '/machines/fin-app-02/programs/Ledger');
  const tile = page.getByRole('link', { name: /^hr-app-01/ });
  await expect(tile).toHaveCount(1);
  await tile.click();
  await expect(page).toHaveURL(`${AWAY}/machines/hr-app-01`);
  const desktop = page.getByRole('region', { name: 'desktop' });
  await expect(desktop).toContainText('Restricted Admin in Remote Desktop Connection');
  await expect(desktop.getByRole('textbox', { name: 'Remote Desktop command' })).toHaveValue(command);
  await desktop.getByRole('button', { name: 'Copy command' }).click();
  await expect(desktop.getByRole('status')).toHaveText('Command copied.');
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(command);
  await accessible(page);

  await page.goto('/machines/hr-app-01/desktop');
  await expect(desktop.getByRole('textbox', { name: 'Remote Desktop command' })).toHaveValue(command);
  expect(asked.filter((request) => request.method() === 'POST' && request.url().includes('/api/sessions'))).toEqual([]);
  expect(sockets).toEqual([]);
});

test('one management tile opens Restricted Admin by default and offers certificate SSO explicitly', async ({ page }) => {
  const requests: URL[] = [];
  await page.route('**/api/machines', async (route) => {
    const response = await route.fetch();
    const catalog = (await response.json()) as { machines: { name: string; sign_in_methods?: string[] }[] };
    const machine = catalog.machines.find((one) => one.name === 'hr-app-01');
    expect(machine).toBeDefined();
    if (machine) machine.sign_in_methods = ['restricted-admin-sso', 'themselves'];
    await route.fulfill({ response, json: catalog });
  });
  await page.route('**/api/sessions?*', async (route) => {
    requests.push(new URL(route.request().url()));
    await route.fulfill({ status: 403, body: 'Test admission refused.' });
  });
  await page.goto('/');
  const tile = page.getByRole('link', { name: /^hr-app-01/ });
  await expect(tile).toHaveCount(1);
  await expect(tile).toHaveAttribute('href', '/machines/hr-app-01/desktop');
  await expect(page.getByRole('link', { name: 'Open with certificate SSO on hr-app-01', exact: true })).toHaveCount(1);
  await accessible(page);
  await tile.click();
  await expect.poll(() => requests.length).toBe(1);
  expect(requests[0]?.searchParams.get('signs_in')).toBeNull();
  await page.goto('/');
  await page.getByRole('link', { name: 'Open with certificate SSO on hr-app-01', exact: true }).click();
  await expect(page).toHaveURL(`${AWAY}/machines/hr-app-01/desktop/themselves`);
  await expect.poll(() => requests.length).toBe(2);
  expect(requests[1]?.searchParams.get('signs_in')).toBe('themselves');
  await page.reload();
  await expect.poll(() => requests.length).toBe(3);
  expect(requests[2]?.searchParams.get('signs_in')).toBe('themselves');
  await page.goto('/machines/hr-app-01');
  await expect(page.getByRole('link', { name: 'Open with Restricted Admin', exact: true })).toBeVisible();
  await expect(page.getByRole('link', { name: 'Open with certificate SSO', exact: true })).toBeVisible();
  await accessible(page);
});

test('a machine has a page of its own, which says what it offers and what it is', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('link', { name: /^fin-app-02/ }).click();
  await expect(page).toHaveURL(`${AWAY}/machines/fin-app-02`);
  await expect(page).toHaveTitle('fin-app-02 · away');
  await expect(page.getByRole('heading', { level: 1, name: 'fin-app-02' })).toBeVisible();
  // it is a page of the machines
  await expect(page.getByRole('navigation', { name: 'views' }).getByRole('link', { name: 'machines' })).toHaveAttribute('aria-current', 'page');
  // everything it offers is opened by a click, so nothing is said of what Away doesn't open
  await expect(page.getByText("It doesn't open shells yet.")).toHaveCount(0);
  await expect(page.getByRole('region', { name: 'programs 4' }).getByRole('link', { name: 'Ledger' })).toHaveAttribute('href', '/machines/fin-app-02/programs/Ledger');
  await expect(page.getByRole('region', { name: 'desktop' })).toContainText('Windows desktop');
  const programs = page.getByRole('region', { name: 'programs 4' });
  await expect(programs.getByRole('listitem')).toHaveText(['Ledger', 'Payroll', 'Reports', 'Mail']);
  await expect(programs.getByRole('listitem').nth(0).locator('img.icon')).toHaveAttribute('src', /^\/api\/icons\/[0-9a-f]{32}\.png$/);
  await expect(page.getByRole('region', { name: 'shell' })).toHaveCount(0);
  const about = page.getByRole('region', { name: 'about this machine' });
  await expect(about).toContainText('What it isWindows machine');
  await expect(about).toContainText('Addressfin-app-02.corp.example');
  await expect(about).toContainText('Groupsfinance');
  await accessible(page);

  // a link to a machine leads to it, and a farm says its collection
  await page.goto('/machines/Desktops');
  await expect(page).toHaveTitle('Desktops · away');
  await expect(page.getByRole('region', { name: 'about this machine' })).toContainText('CollectionDesktops');
  await expect(page.getByRole('region', { name: 'about this machine' })).toContainText('Groupsnone');
  await page.goto('/machines/dev-linux-03');
  await expect(page.getByRole('region', { name: 'shell' })).toContainText('A shell on the machine');
  await expect(page.getByRole('region', { name: 'desktop' })).toContainText('Linux desktop');
  // a machine that offers what Away doesn't open yet says so
  await expect(page.getByText("This version of Away opens desktops, and the programs of Windows machines. It doesn't open shells yet.")).toBeVisible();

  // on a phone nothing is wider than the screen
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)).toBe(0);
  await accessible(page);
  await page.setViewportSize({ width: 1280, height: 800 });
  // and back to the machines, with the keyboard
  await page.getByRole('main').getByRole('link', { name: 'machines' }).focus();
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(`${AWAY}/machines`);
});

test('the programs have a page of their own, and so have the machines', async ({ page }) => {
  await page.goto('/');
  const rail = page.getByRole('navigation', { name: 'views' });
  await rail.getByRole('link', { name: 'programs' }).click();
  await expect(page).toHaveURL(`${AWAY}/programs`);
  await expect(page).toHaveTitle('programs · away');
  await expect(page.getByRole('heading', { level: 1, name: 'programs' })).toBeAttached();
  // every program one may open, in one grid, in the order of the files
  await expect(page.locator('section.grp h2')).toHaveText(['programs 4']);
  expect(await tiles(page, 'programs 4')).toEqual([
    ['Ledger', 'program on fin-app-02'],
    ['Payroll', 'program on fin-app-02'],
    ['Reports', 'program on fin-app-02'],
    ['Mail', 'program on fin-app-02'],
  ]);
  const find = page.getByRole('searchbox', { name: 'find a program…' });
  await find.fill('pay');
  await expect(page.locator('a.m .name')).toHaveText(['Payroll']);
  await find.fill('xyz');
  await expect(page.getByRole('status')).toContainText('No program matches “xyz”.');
  await accessible(page);

  // the machines, in the groups of the files, without their programs
  await rail.getByRole('link', { name: 'machines' }).click();
  await expect(page).toHaveURL(`${AWAY}/machines`);
  await expect(page).toHaveTitle('machines · away');
  await expect(page.locator('section.grp h2')).toHaveText(['engineering 3', 'design 1', 'finance 2', 'other machines 1']);
  expect(await tiles(page, 'finance 2')).toEqual([
    ['fin-app-02', 'Windows desktop, 4 programs'],
    ['hr-app-01', 'Windows desktop'],
  ]);
  await page.getByRole('searchbox', { name: 'find a machine…' }).fill('mac');
  await expect(page.locator('a.m .name')).toHaveText(['mac-design-01']);
  await accessible(page);
  // a Mac that offers its desktop and nothing else is opened by a click, as any desktop
  await page.getByRole('link', { name: /^mac-design-01/ }).click();
  await expect(page).toHaveURL(`${AWAY}/machines/mac-design-01/desktop`);

  // someone who is in staff alone: the programs and the machines the one rule gives
  await service({ person: 'person' });
  await page.goto('/sign-in?to=/machines');
  await expect(page.locator('section.grp h2')).toHaveText(['finance 2', 'other machines 1']);
  await page.goto('/programs');
  await expect(page.locator('section.grp h2')).toHaveText(['programs 4']);
});

test('those who administer see what is in force and the file each thing comes from', async ({ page }) => {
  await page.goto('/administration');
  await expect(page.getByRole('tab', { name: 'machines' })).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByText(/^In force since .+, when the files were last applied\. To change a machine, change its file\.$/)).toBeVisible();
  const machines = page.getByRole('table', { name: 'machines' });
  // the seven machines of the files, and the two that the farm publishes
  await expect(machines.getByRole('row')).toHaveCount(10);
  await expect(machines.getByRole('row').nth(0)).toHaveText(/machine\s*what it is\s*groups\s*who reaches it\s*file/);
  const farm = machines.getByRole('row', { name: /^Desktops/ });
  await expect(farm).toContainText('Windows desktop');
  await expect(farm).toContainText('staff-finance gives it to staff');
  await expect(farm).toContainText('machines/engineering.yaml:30');
  await expect(machines.getByRole('row', { name: /^mac-design-01/ })).toContainText('admins-engineering gives it to away-admins');
  // filtered by a name, a group or a file
  await page.getByRole('searchbox', { name: 'filter machines…' }).fill('finance.yaml');
  await expect(machines.getByRole('row')).toHaveCount(3);
  await accessible(page);

  // the rules, on a page of their own
  await page.getByRole('tab', { name: 'rules' }).click();
  await expect(page).toHaveURL(`${AWAY}/administration/rules`);
  await expect(page.getByRole('navigation', { name: 'views' }).getByRole('link', { name: 'administration' })).toHaveAttribute('aria-current', 'page');
  const rules = page.getByRole('table', { name: 'rules' });
  // in the files' order: the farm's file comes before the folder of rules
  await expect(rules.getByRole('row')).toHaveText([/rule\s*who\s*reaches\s*file/, /farm-users-published\s*farm-users\s*published\s*farm\.yaml:6/, /staff-finance\s*staff\s*finance, Desktops\s*rules\/access\.yaml:4/, /admins-engineering\s*away-admins\s*engineering, mac-design-01\s*rules\/access\.yaml:8/]);
  await expect(page.getByText('To change a rule, change its file.')).toBeVisible();
  await accessible(page);
  await page.reload();
  await expect(page.getByRole('tab', { name: 'rules' })).toHaveAttribute('aria-selected', 'true');
});

// Tells the stand-in for a farm what to publish from now on.
async function farm(told: Record<string, string>) {
  const answer = await fetch(`${FARM}/stand-in?${new URLSearchParams(told)}`, { method: 'POST' });
  expect(answer.ok).toBe(true);
}

test('a farm says itself what it publishes, and a new program shows without anybody touching a file', async ({ page }) => {
  // someone a rule gives what the farm publishes, and the finance machines as everyone of staff
  await service({ person: 'of the farm' });
  await page.goto('/programs');
  await expect(page.getByRole('button', { name: 'Dana Kim, your account' })).toBeVisible();
  const count = page.locator('section.grp h2');
  await expect(count).toHaveText(['programs 6']);
  // what the farm publishes comes where the farm is written: its file is the first
  expect((await tiles(page, 'programs 6')).slice(0, 2)).toEqual([
    ['Calculator', 'program on Work Resources'],
    ['Notepad', 'program on Work Resources'],
  ]);
  // a program's icon is the farm's own, and Away serves it
  const icon = page.getByRole('link', { name: /^Calculator/ }).locator('img.icon');
  await expect(icon).toHaveAttribute('src', /^\/api\/icons\/[0-9a-f]{32}\.png$/);
  expect(await icon.evaluate((picture: HTMLImageElement) => picture.complete && picture.naturalWidth)).toBe(32);

  try {
    // the farm publishes a program more: Away shows it by itself
    await farm({ publishes: 'Paint', collection: 'Tools' });
    await expect(async () => {
      await page.reload();
      await expect(count).toHaveText(['programs 7'], { timeout: 1000 });
    }).toPass({ timeout: 20_000 });
    await expect(page.getByRole('link', { name: /^Paint/ })).toContainText('program on Work Resources');
  } finally {
    await farm({ withdraws: 'Paint' });
  }
  // and what the farm publishes no longer is gone
  await expect(async () => {
    await page.reload();
    await expect(count).toHaveText(['programs 6'], { timeout: 1000 });
  }).toPass({ timeout: 20_000 });

  // the farm's desktop is a machine, and its programs are those of a machine with the farm's name
  await page.goto('/machines');
  await expect(page.locator('section.grp h2')).toHaveText(['published 2', 'finance 2', 'other machines 1']);
  expect(await tiles(page, 'published 2')).toEqual([
    ['Farm Desktop', 'Windows desktop'],
    ['Work Resources', '2 programs on Windows'],
  ]);
  await page.getByRole('link', { name: /^Work Resources/ }).click();
  await expect(page.getByRole('region', { name: 'about this machine' })).toContainText('CollectionTools');
  await accessible(page);
});

test('those who administer see the farms, and what keeps a feed from being read', async ({ page }) => {
  await page.goto('/administration');
  await page.getByRole('tab', { name: 'farms' }).click();
  await expect(page).toHaveURL(`${AWAY}/administration/farms`);
  await expect(page.getByText('A farm says itself what it publishes: Away asks its feed every few minutes.')).toBeVisible();
  const farms = page.getByRole('table', { name: 'farms' });
  await expect(farms.getByRole('row').nth(0)).toHaveText(/farm\s*feed\s*groups\s*publishes\s*last read\s*file/);
  const row = farms.getByRole('row', { name: /^Work Resources/ });
  await expect(row).toContainText(`${FARM}/RDWeb/Feed/webfeed.aspx`);
  await expect(row).toContainText('published');
  await expect(row).toContainText('1 desktop, 2 programs');
  await expect(row).toContainText('farm.yaml:2');
  await accessible(page);

  // what the farm publishes is in force like the machines of the files
  await page.getByRole('tab', { name: 'machines' }).click();
  await expect(page.getByRole('table', { name: 'machines' }).getByRole('row', { name: /^Farm Desktop/ })).toContainText('farm-users-published gives it to farm-users');

  try {
    // the farm answers no longer: what it published stays, and the reason shows
    await farm({ answers: 'false' });
    const failed = page.getByRole('status').filter({ hasText: 'The feed of Work Resources could not be read.' });
    await expect(async () => {
      await page.reload();
      await expect(failed).toBeVisible({ timeout: 1000 });
    }).toPass({ timeout: 20_000 });
    await expect(failed).toContainText("The farm's feed answered with the status 503. What it published before stays.");
    await expect(page.getByRole('table', { name: 'machines' }).getByRole('row', { name: /^Farm Desktop/ })).toHaveCount(1);
    await accessible(page);
  } finally {
    await farm({ answers: 'true' });
  }
  await expect(async () => {
    await page.reload();
    await expect(page.getByRole('status').filter({ hasText: 'could not be read' })).toHaveCount(0, { timeout: 1000 });
  }).toPass({ timeout: 20_000 });
});

test('a changed file with a mistake in it is refused with its line and its reason, and what was in force stays', async ({ page }) => {
  const file = `${FILES}/machines/finance.yaml`;
  const before = readFileSync(file, 'utf8');
  try {
    // a machine more, with a part that no machine has
    writeFileSync(file, `${before}\n  - name: fin-app-03\n    kind: windows\n    address: fin-app-03.corp.example\n    prot: 3389\n    desktop: true\n`);
    await page.goto('/administration');
    const refused = page.getByRole('status').filter({ hasText: 'A change to machines/finance.yaml was not applied on ' });
    await expect(async () => {
      await page.reload();
      await expect(refused).toBeVisible({ timeout: 1000 });
    }).toPass({ timeout: 20_000 });
    await expect(refused).toContainText('In line 24, “prot” is not something a machine has. What was in force before stays.');
    await expect(page.getByRole('table', { name: 'machines' }).getByRole('row')).toHaveCount(10);
    await accessible(page);
    // and people go on seeing what they saw
    await page.goto('/');
    await expect(page.locator('section.grp h2')).toHaveText(['engineering 3', 'design 1', 'finance 6', 'other machines 1']);

    // the mistake put right: the machine is there, and nothing is refused any more
    writeFileSync(file, `${before}\n  - name: fin-app-03\n    kind: windows\n    address: fin-app-03.corp.example\n    groups: [finance]\n    desktop: true\n`);
    await expect(async () => {
      await page.reload();
      await expect(page.locator('section.grp h2')).toHaveText(['engineering 3', 'design 1', 'finance 7', 'other machines 1'], { timeout: 1000 });
    }).toPass({ timeout: 20_000 });
    await page.goto('/administration');
    await expect(page.getByRole('table', { name: 'machines' }).getByRole('row')).toHaveCount(11);
    await expect(refused).toHaveCount(0);
  } finally {
    writeFileSync(file, before);
  }
  // as it was before, for the tests that follow
  await expect(async () => {
    await page.goto('/');
    await expect(page.locator('section.grp h2')).toHaveText(['engineering 3', 'design 1', 'finance 6', 'other machines 1'], { timeout: 1000 });
  }).toPass({ timeout: 20_000 });
});

test('nothing of the sign-in is in the page: one cookie that no script can read', async ({ page, context }) => {
  await page.goto('/');
  await expect(page).toHaveTitle('home · away');
  const cookies = await context.cookies(AWAY);
  expect(cookies.map((cookie) => cookie.name)).toEqual(['__Host-away']);
  expect(cookies[0]).toMatchObject({ httpOnly: true, secure: true, sameSite: 'Lax', path: '/' });
  expect(await page.evaluate(() => [document.cookie, window.localStorage.length, window.sessionStorage.length])).toEqual(['', 0, 0]);
  // what the page is told about who is signed in holds no token
  const who = await page.evaluate(() => fetch('/api/who').then((answer) => answer.text()));
  expect(who).toContain('"signed_in":true');
  expect(who).not.toMatch(/eyJ|token/);
});

test('every view has an address, and back and forward lead through them', async ({ page }) => {
  await page.goto('/');
  const rail = page.getByRole('navigation', { name: 'views' });
  await rail.getByRole('link', { name: 'sessions' }).click();
  await expect(page).toHaveURL(`${AWAY}/sessions`);
  await expect(page.getByRole('heading', { name: 'no sessions are open' })).toBeVisible();
  await accessible(page);
  await rail.getByRole('link', { name: 'administration' }).click();
  await expect(page).toHaveURL(`${AWAY}/administration`);
  await expect(page.getByRole('heading', { level: 1, name: 'administration' })).toBeVisible();
  await accessible(page);
  await page.goBack();
  await expect(page).toHaveTitle('sessions · away');
  await page.goBack();
  await expect(page).toHaveTitle('home · away');
  await page.goForward();
  await expect(rail.getByRole('link', { name: 'sessions' })).toHaveAttribute('aria-current', 'page');
  // a reload stays where it is, and the mark leads home
  await page.reload();
  await expect(page).toHaveTitle('sessions · away');
  await page.getByRole('link', { name: 'away, home' }).click();
  await expect(page).toHaveURL(`${AWAY}/`);
  // an address that is nothing says so, inside the frame
  await page.goto('/no-such-page');
  await expect(page.getByRole('heading', { name: 'nothing is at this address' })).toBeVisible();
  await accessible(page);
  await page.getByRole('link', { name: 'go home' }).click();
  await expect(page).toHaveTitle('home · away');
});

test('the whole frame works with the keyboard alone', async ({ page }) => {
  await page.goto('/');
  await expect(page).toHaveTitle('home · away');
  // the Tab key goes from the link that skips to the page, to the mark, the avatar, the rail, and then the page
  const order: string[] = [];
  for (let stop = 0; stop < 9; stop += 1) {
    await page.keyboard.press('Tab');
    order.push(await focused(page));
  }
  expect(order).toEqual(['skip to the page', 'away, home', 'AU, Alex Urban, your account', 'home', 'programs', 'machines', 'sessions', 'administration', 'settings']);
  // a view under the keyboard's focus says its name
  await expect(page.locator('.rail .it-settings + .nc-tooltip__bubble')).toBeVisible();
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(`${AWAY}/settings`);

  // the link that skips to the page
  await page.goto('/');
  await expect(page).toHaveTitle('home · away');
  await page.keyboard.press('Tab');
  await expect(page.getByRole('link', { name: 'skip to the page' })).toBeInViewport();
  await page.keyboard.press('Enter');
  expect(await page.evaluate(() => document.activeElement?.id)).toBe('page');

  // the avatar's menu: opened, gone through and left again
  const avatar = page.getByRole('button', { name: 'Alex Urban, your account' });
  await avatar.focus();
  await page.keyboard.press('Enter');
  await expect(avatar).toHaveAttribute('aria-expanded', 'true');
  const menu = page.getByRole('menu');
  await expect(menu).toContainText('Alex Urban');
  await expect(menu).toContainText('alex.urban@example.com');
  expect(await focused(page)).toBe('settings');
  await accessible(page);
  await page.keyboard.press('ArrowDown');
  expect(await focused(page)).toBe('sign out');
  await page.keyboard.press('ArrowDown');
  expect(await focused(page)).toBe('settings');
  await page.keyboard.press('End');
  expect(await focused(page)).toBe('sign out');
  await page.keyboard.press('Escape');
  await expect(menu).toBeHidden();
  await expect(avatar).toBeFocused();

  // signing out, and in again
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('End');
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(`${AWAY}/?signed-out`);
  await expect(page.getByRole('status')).toHaveText("You're signed out.");
  await expect(page.getByText("You sign in with your organisation's account.")).toBeVisible();
  await accessible(page);
  await page.keyboard.press('Tab');
  expect(await focused(page)).toBe('sign in');
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(`${AWAY}/`);
  await expect(page).toHaveTitle('home · away');
});

test('signing out ends the sign-in, and the page of someone who is signed out sends nobody on by itself', async ({ page, context }) => {
  await page.goto('/sessions');
  await page.getByRole('button', { name: 'Alex Urban, your account' }).click();
  await page.getByRole('menuitem', { name: 'sign out' }).click();
  await expect(page).toHaveURL(`${AWAY}/?signed-out`);
  expect(await context.cookies(AWAY)).toEqual([]);
  await page.reload();
  await expect(page.getByRole('button', { name: 'sign in' })).toBeVisible();
  // any other address of Away signs the person in again, and leads where it says
  await page.goto('/sessions');
  await expect(page).toHaveTitle('sessions · away');
});

test('on a phone the views are a bar of icons at the foot, and a rail when it is held sideways', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  await expect(page).toHaveTitle('home · away');
  const views = page.getByRole('navigation', { name: 'views' });
  // one navigation shows: the bar at the foot, with the views and without the settings
  await expect(views).toHaveCount(1);
  await expect(views.getByRole('link')).toHaveText(['', '', '', '', '']);
  const tabs = await views.getByRole('link').evaluateAll((links) =>
    links.map((link) => {
      const box = link.getBoundingClientRect();
      return { name: link.getAttribute('aria-label'), height: box.height, bottom: Math.round(box.bottom), current: link.getAttribute('aria-current') };
    }),
  );
  expect(tabs.map((tab) => tab.name)).toEqual(['home', 'programs', 'machines', 'sessions', 'administration']);
  expect(tabs[0]?.current).toBe('page');
  for (const tab of tabs) {
    expect(tab.height).toBeGreaterThanOrEqual(48);
    expect(tab.bottom).toBe(844);
  }
  await expect(page.getByRole('link', { name: 'away, home' })).toHaveText('away');
  // nothing needs scrolling sideways, and everything that is pressed is at least 48 px high
  expect(await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)).toBe(0);
  const avatar = page.getByRole('button', { name: 'Alex Urban, your account' });
  expect((await avatar.boundingBox())?.height).toBeGreaterThanOrEqual(48);
  await accessible(page);
  // the settings are in the avatar's menu
  await avatar.click();
  for (const item of await page.getByRole('menuitem').all()) {
    expect((await item.boundingBox())?.height).toBeGreaterThanOrEqual(48);
  }
  await page.getByRole('menuitem', { name: 'settings' }).click();
  await expect(page).toHaveURL(`${AWAY}/settings`);
  expect(await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)).toBe(0);
  await accessible(page);

  // held sideways: the views are a rail down the left edge, and the page keeps its height
  await page.setViewportSize({ width: 780, height: 360 });
  await expect(views).toHaveCount(1);
  const rail = await views.boundingBox();
  expect(rail?.x).toBe(0);
  expect(rail?.width).toBe(80);
  await expect(views.getByRole('link')).toHaveCount(5);
  // every view is on the screen, also on a low one
  await page.setViewportSize({ width: 700, height: 320 });
  for (const link of await views.getByRole('link').all()) await expect(link).toBeInViewport({ ratio: 1 });
  await accessible(page);
});

test('someone who administers nothing has no administration', async ({ page }) => {
  await service({ person: 'person' });
  await page.goto('/');
  await expect(page.getByRole('button', { name: 'Robin Meyer, your account' }).locator('.av')).toHaveText('RM');
  const rail = page.getByRole('navigation', { name: 'views' });
  await expect(rail.getByRole('link')).toHaveCount(5);
  await expect(rail.getByRole('link', { name: 'administration' })).toHaveCount(0);
  await page.goto('/administration');
  await expect(page.getByRole('heading', { name: 'nothing is at this address' })).toBeVisible();
});

test('a sign-in that has run out asks for a new one over the page, and signing in again leads back', async ({ page, context }) => {
  // what the service signs is good for a little over a minute, so the server renews it at once
  await service({ signs_for: '61', refuses_renewals: 'true' });
  await page.goto('/settings');
  await expect(page).toHaveTitle('settings · away');
  const before = (await context.cookies(AWAY))[0]?.value;
  const card = page.getByRole('alertdialog', { name: 'sign in again' });
  await expect(async () => {
    await page.reload();
    await expect(card).toBeVisible({ timeout: 1000 });
  }).toPass({ timeout: 20_000 });
  await expect(card).toContainText('Your sign-in has run out.');
  await expect(card.getByRole('button', { name: 'sign in' })).toBeFocused();
  await accessible(page);

  await service({ reset: 'true' });
  await card.getByRole('button', { name: 'sign in' }).click();
  await expect(page).toHaveURL(`${AWAY}/settings`);
  await expect(card).toBeHidden();
  expect((await context.cookies(AWAY))[0]?.value).toBe(before);
});

test('someone who gives up on the sign-in page sees how one signs in, and goes in no circles', async ({ page }) => {
  await service({ sends_back_with: 'access_denied' });
  const { asked } = watch(page);
  await page.goto('/sessions');
  await expect(page).toHaveURL(`${AWAY}/?sign-in=none`);
  await expect(page.getByRole('heading', { level: 1, name: 'away' })).toBeVisible();
  await expect(page.getByRole('status')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'sign in' })).toBeVisible();
  await page.waitForTimeout(500);
  expect(asked.filter((request) => request.url().startsWith(`${SIGN_IN_SERVICE}/authorize?`))).toHaveLength(1);
  await accessible(page);
  await service({ reset: 'true' });
  await page.getByRole('button', { name: 'sign in' }).click();
  await expect(page).toHaveTitle('home · away');
});

test('a sign-in service that does not answer is said not to answer, with the reason and whom to turn to', async ({ page }) => {
  await page.goto(`${AWAY_WITHOUT_SERVICE}/settings`);
  await expect(page).toHaveURL(`${AWAY_WITHOUT_SERVICE}/?sign-in=failed`);
  await expect(page).toHaveTitle("couldn't sign you in · away");
  await expect(page.getByRole('heading', { name: "couldn't sign you in" })).toBeVisible();
  await expect(page.getByText("The sign-in service didn't answer.")).toBeVisible();
  await expect(page.getByText('Questions go to it-help@example.com.')).toBeVisible();
  const details = page.locator('details');
  await expect(details.locator('p')).toBeHidden();
  await details.locator('summary').click();
  await expect(details.locator('p')).toContainText("The sign-in service: it couldn't be reached");
  await accessible(page);
  // trying again fails the same way, and says so again
  await page.getByRole('button', { name: 'try again' }).click();
  await expect(page).toHaveURL(`${AWAY_WITHOUT_SERVICE}/?sign-in=failed`);
  await expect(page.getByRole('heading', { name: "couldn't sign you in" })).toBeVisible();
  // a reload, with nothing new to say, shows how one signs in
  await page.reload();
  await expect(page.getByRole('button', { name: 'sign in' })).toBeVisible();
});

test.describe('with a database', () => {
  test.skip(!DATABASE, 'no database to test against: AWAY_TEST_DATABASE is not set');

  test('a password Away keeps for machines is typed once, sealed in the browser, and never shown again', async ({ page }) => {
    // what the page sends to keep a password
    const sent: Uint8Array[] = [];
    page.on('request', (request) => {
      if (request.url().includes('/api/kept') && request.method() === 'PUT') sent.push(new Uint8Array(request.postDataBuffer() ?? []));
    });
    const holds = (bytes: Uint8Array | undefined, text: string) => {
      const sought = new TextEncoder().encode(text);
      return bytes !== undefined && bytes.some((_, at) => sought.every((byte, nth) => bytes[at + nth] === byte));
    };
    await page.goto(`${AWAY_THAT_KEEPS}/administration/passwords`);
    await expect(page.getByRole('tab', { name: 'passwords' })).toHaveAttribute('aria-selected', 'true');
    const passwords = page.getByRole('table', { name: 'passwords' });
    const mac = passwords.getByRole('row', { name: /^mac-02/ });
    await expect(mac).toContainText('mac-02');
    await expect(mac).toContainText('not yet: people type it');
    await accessible(page);

    // kept: typed once, in a dialog of its own
    await mac.getByRole('button', { name: 'keep a password' }).click();
    const keeping = page.getByRole('dialog', { name: 'keep the password mac-02' });
    await expect(keeping).toContainText('For mac-02.');
    await keeping.getByLabel('Password').fill('a desktop');
    await accessible(page);
    await keeping.getByRole('button', { name: 'keep it' }).click();
    await expect(keeping).toBeHidden();
    await expect(mac).toContainText(/since .+, by /);
    // what left the browser is sealed: it begins as a sealed secret does, and holds
    // nothing of the password
    expect(sent).toHaveLength(1);
    expect(new TextDecoder().decode(sent[0]?.subarray(0, 4))).toBe('AKS1');
    expect(holds(sent[0], 'a desktop')).toBe(false);
    // and nothing of it comes back: the page is told who kept it and since when, alone
    const told = await page.evaluate(async () => (await fetch('/api/kept')).text());
    expect(told).not.toContain('AKS1');
    expect(told).toContain('"kept":true');

    // replaced, and removed: then the machine asks for it again
    await mac.getByRole('button', { name: 'replace' }).click();
    await page.getByRole('dialog', { name: 'keep the password mac-02' }).getByLabel('Password').fill('another desktop');
    await page.keyboard.press('Enter');
    await expect(page.getByRole('dialog', { name: 'keep the password mac-02' })).toBeHidden();
    expect(sent).toHaveLength(2);
    await mac.getByRole('button', { name: 'remove' }).click();
    const removing = page.getByRole('dialog', { name: 'remove the password mac-02' });
    await expect(removing).toContainText('mac-02 will ask for the password again.');
    await removing.getByRole('button', { name: 'remove' }).click();
    await expect(mac).toContainText('not yet: people type it');
  });

  test('what a person stars is on home, in the order they starred it, on every browser they sign in with', async ({ page, browser }) => {
    const seen = watch(page);
    // nothing is starred yet: home says where the programs and the machines are
    await page.goto(`${AWAY_THAT_KEEPS}/`);
    await expect(page.getByRole('heading', { name: 'nothing on home yet' })).toBeVisible();
    await expect(page.getByText('What you star is here. Every program and every machine you can reach is on its own page.')).toBeVisible();
    await accessible(page);
    await page.locator('.fill').getByRole('link', { name: 'programs' }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/programs`);

    // a star is a button beside the tile's link: with the pointer, and with the keyboard
    const ledger = page.getByRole('button', { name: 'add to favourites: Ledger' });
    await expect(ledger).toHaveAttribute('aria-pressed', 'false');
    await expect(ledger).toHaveAttribute('title', 'add to favourites');
    await ledger.click();
    const starred = page.getByRole('button', { name: 'remove from favourites: Ledger' });
    await expect(starred).toHaveAttribute('aria-pressed', 'true');
    await page.getByRole('button', { name: 'add to favourites: Mail' }).focus();
    await page.keyboard.press('Enter');
    await expect(page.getByRole('button', { name: 'remove from favourites: Mail' })).toBeVisible();
    await accessible(page);

    // a machine is starred on its own page, beside its name, and a program there too
    await page.goto(`${AWAY_THAT_KEEPS}/machines`);
    await page.getByRole('link', { name: /^fin-app-02/ }).click();
    await expect(page.getByRole('button', { name: 'remove from favourites: Ledger' })).toBeVisible();
    await page.getByRole('button', { name: 'add to favourites: fin-app-02' }).click();
    await expect(page.getByRole('button', { name: 'remove from favourites: fin-app-02' })).toBeVisible();
    await accessible(page);

    // home holds them, the first starred first
    const home = [
      ['Ledger', 'program on fin-app-02'],
      ['Mail', 'program on fin-app-02'],
      ['fin-app-02', 'Windows desktop, 4 programs'],
    ];
    await page.goto(`${AWAY_THAT_KEEPS}/`);
    await expect(page.locator('section.grp h2')).toHaveText(['favourites 3']);
    expect(await tiles(page, 'favourites 3')).toEqual(home);
    await accessible(page);
    // the field finds among them
    await page.getByRole('searchbox', { name: 'find a machine or a program…' }).fill('mail');
    await expect(page.locator('section.grp h2')).toHaveText(['favourites 1']);
    await page.getByRole('searchbox', { name: 'find a machine or a program…' }).fill('');

    // they are kept with the person: another browser that signs in has them too
    const elsewhere = await browser.newContext();
    try {
      const other = await elsewhere.newPage();
      await other.goto(`${AWAY_THAT_KEEPS}/`);
      await expect(other.locator('section.grp h2')).toHaveText(['favourites 3']);
      expect(await tiles(other, 'favourites 3')).toEqual(home);
    } finally {
      await elsewhere.close();
    }

    // a star taken away on home takes the tile with it, and the programs' page knows
    await page.getByRole('button', { name: 'remove from favourites: Ledger' }).click();
    await expect(page.locator('section.grp h2')).toHaveText(['favourites 2']);
    await page.reload();
    // the page that was loaded anew has to have drawn them before they are read
    await expect(page.locator('section.grp h2')).toHaveText(['favourites 2']);
    expect(await tiles(page, 'favourites 2')).toEqual(home.slice(1));
    await page.goto(`${AWAY_THAT_KEEPS}/programs`);
    await expect(page.getByRole('button', { name: 'add to favourites: Ledger' })).toHaveAttribute('aria-pressed', 'false');
    await expect(page.getByRole('button', { name: 'remove from favourites: Mail' })).toHaveAttribute('aria-pressed', 'true');

    // with the last star gone, home says again where everything is
    await page.getByRole('button', { name: 'remove from favourites: Mail' }).click();
    await page.goto(`${AWAY_THAT_KEEPS}/machines/fin-app-02`);
    await page.getByRole('button', { name: 'remove from favourites: fin-app-02' }).click();
    await expect(page.getByRole('button', { name: 'add to favourites: fin-app-02' })).toBeVisible();
    await page.goto(`${AWAY_THAT_KEEPS}/`);
    await expect(page.getByRole('heading', { name: 'nothing on home yet' })).toBeVisible();

    // nothing was asked of anyone but Away, and the browser complained of nothing
    expect(seen.asked.filter((request) => !request.url().startsWith(AWAY_THAT_KEEPS) && !request.url().startsWith('http://127.0.0.1:18085')).map((request) => request.url())).toEqual([]);
    expect(seen.complaints).toEqual([]);
  });
});

// A pixel of a session's screen: red, green, blue. It is read off a copy, so that the
// page's own canvas is asked nothing it is not made for.
async function pixel(page: Page, x: number, y: number): Promise<number[]> {
  return page.getByRole('application').evaluate(
    (screen: HTMLCanvasElement, [left, top]) => {
      const copy = document.createElement('canvas');
      copy.width = 1;
      copy.height = 1;
      const drawn = copy.getContext('2d', { willReadFrequently: true })!;
      drawn.drawImage(screen, left, top, 1, 1, 0, 0, 1, 1);
      return Array.from(drawn.getImageData(0, 0, 1, 1).data.slice(0, 3));
    },
    [x, y] as const,
  );
}

// A place of a machine's screen as a place of its picture in the window. The picture is
// fitted to the window, so a pixel of the screen is seldom a pixel of the window.
async function placeOn(screen: Locator, x: number, y: number): Promise<{ x: number; y: number }> {
  return screen.evaluate(
    (canvas: HTMLCanvasElement, [left, top]) => {
      const shown = canvas.getBoundingClientRect();
      return { x: (left * shown.width) / canvas.width, y: (top * shown.height) / canvas.height };
    },
    [x, y] as const,
  );
}

// A finger on the window, as a browser tells of one.
function finger(on: Locator, id: number) {
  const says = (what: string) => (x: number, y: number) =>
    on.dispatchEvent(what, { pointerType: 'touch', pointerId: id, isPrimary: id === 1, clientX: x, clientY: y, bubbles: true, cancelable: true });
  return { down: says('pointerdown'), move: says('pointermove'), up: says('pointerup') };
}

test.describe('a session', () => {
  test.skip(!DATABASE, 'no database to test against: AWAY_TEST_DATABASE is not set');

  test("the pointer takes the shapes the machine gives it, such as the arrows over the edge of a window", async ({ page }) => {
    const seen = watch(page);
    await page.goto(`${AWAY_THAT_KEEPS}/machines/desk-01/desktop`);
    await page.getByLabel('Name').fill('CORP\\alex.urban');
    await page.getByLabel('Password').fill('a password that exists for these tests alone');
    await page.getByRole('button', { name: 'sign in' }).click();
    const screen = page.getByRole('application', { name: 'the desktop of desk-01' });
    await expect.poll(() => pixel(page, 10, 10)).not.toEqual([0, 0, 0]);
    const box = (await screen.boundingBox())!;
    const cursor = () => screen.evaluate((canvas) => (canvas as HTMLCanvasElement).style.cursor);
    // over the right edge of what the stand-in shows it gives the pointer the arrows
    // that resize a window: the shape of its own, with its point
    await page.mouse.move(box.x + box.width - 2, box.y + box.height / 2);
    await expect.poll(cursor).toMatch(/^url\("?blob:[^)]+"?\) \d+ \d+, default$/);
    // away from it the usual arrow, and over it again the same shape, which the machine
    // names by its place this time
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await expect.poll(cursor).toBe('');
    await page.mouse.move(box.x + box.width - 3, box.y + box.height / 2);
    await expect.poll(cursor).toMatch(/^url\("?blob:/);
    // a picture the page made itself is shown, and nothing was refused
    expect(seen.complaints).toEqual([]);
  });

  test("a desktop opens: the steps, the machine's question, its screen, keys and the pointer, and its end", async ({ page }) => {
    const seen = watch(page);
    // a machine that offers its desktop and nothing else is opened by a click on its tile
    await page.goto(`${AWAY_THAT_KEEPS}/machines`);
    await page.getByRole('link', { name: /^desk-01/ }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/desk-01/desktop`);
    await expect(page).toHaveTitle('desk-01 · away');
    await expect(page.getByRole('heading', { level: 1, name: 'desk-01' })).toBeVisible();
    await expect(page.getByText('Windows desktop')).toBeVisible();

    // the steps, and the machine's question for a name and a password
    const steps = page.getByRole('list', { name: 'the steps to desk-01' }).getByRole('listitem');
    await expect(page.getByText("desk-01 asks for a name and a password. Away passes them on and doesn't keep them.")).toBeVisible();
    await expect(steps).toHaveText([/^Reaching desk-01$/, /^Checking that it is desk-01$/, /^Signing in on desk-01/, /^Waiting for its first picture$/]);
    await expect(steps.nth(2)).toHaveAttribute('aria-current', 'step');
    await expect(page.getByLabel('Name')).toBeFocused();
    await expect(page.getByRole('button', { name: 'sign in' })).toBeDisabled();
    await accessible(page);

    // a password the machine doesn't take: it is asked for again, and the name stays
    await page.getByLabel('Name').fill('CORP\\alex.urban');
    await page.getByLabel('Password').fill('another password');
    await page.getByLabel('Password').press('Enter');
    await expect(page.getByRole('alert')).toHaveText("desk-01 didn't accept that name and password.");
    await expect(page.getByLabel('Name')).toHaveValue('CORP\\alex.urban');
    await expect(page.getByLabel('Password')).toHaveValue('');
    await expect(page.getByLabel('Password')).toBeFocused();
    await page.getByLabel('Password').fill('a password that exists for these tests alone');
    await page.getByRole('button', { name: 'sign in' }).click();

    // the machine's screen, pixel for pixel, and nothing of Away's around it but the handle
    const screen = page.getByRole('application', { name: 'the desktop of desk-01' });
    await expect(screen).toBeVisible();
    await expect(screen).toBeFocused();
    await expect.poll(() => pixel(page, 10, 10)).toEqual([241, 242, 243]);
    await expect.poll(() => pixel(page, 60, 20)).toEqual([80, 60, 40]);
    expect([await pixel(page, 160, 0), await pixel(page, 160, 1)]).toEqual([
      [0, 0, 0],
      [255, 255, 255],
    ]);
    expect(await screen.evaluate((canvas: HTMLCanvasElement) => [canvas.width, canvas.height])).toEqual([200, 120]);
    await expect(page.getByRole('navigation', { name: 'views' })).toHaveCount(0);
    await accessible(page);

    // a click and a key go to the machine, and what the machine draws for them shows
    await screen.click({ position: await placeOn(screen, 50, 60) });
    await expect.poll(() => pixel(page, 55, 65)).toEqual([224, 64, 32]);
    await page.keyboard.press('a');
    await expect.poll(() => pixel(page, 5, 5)).toEqual([85, 225, 30]);

    // the session's bar: by its handle, and by Ctrl + Alt + Shift pressed and let go alone
    await page.getByRole('button', { name: "open the session's bar" }).click();
    const bar = page.getByRole('toolbar', { name: "the session's bar" });
    // a desktop has the bar across its top, with no rail: the machine has its own taskbar
    await expect(bar).toContainText('desk-01');
    await expect(page.locator('.srail')).toHaveCount(0);
    expect(await bar.getByRole('button').evaluateAll((buttons) => buttons.map((button) => button.getAttribute('aria-label')))).toEqual([
      'keys',
      'clipboard',
      'picture',
      'fill the screen',
      'end',
      'close the bar',
    ]);
    await accessible(page);

    // the keys a browser keeps for itself: a menu under their button, walked with the
    // arrows; Esc closes the menu and leaves the bar
    const keys = bar.getByRole('button', { name: 'keys' });
    await expect(keys).toBeFocused();
    await expect(keys).toHaveAttribute('aria-expanded', 'false');
    await keys.click();
    const kept = page.getByRole('menu', { name: 'keys' });
    await expect(kept.getByRole('menuitem')).toHaveText(['ctrl + alt + del', 'alt + tab', 'alt + f4', 'windows key', 'ctrl + w', 'print screen', 'windows + shift + s']);
    await expect(keys).toHaveAttribute('aria-expanded', 'true');
    await expect(kept.getByRole('menuitem', { name: 'ctrl + alt + del' })).toBeFocused();
    await accessible(page);
    await page.keyboard.press('ArrowUp');
    await expect(kept.getByRole('menuitem', { name: 'windows + shift + s' })).toBeFocused();
    await page.keyboard.press('Escape');
    await expect(kept).toHaveCount(0);
    await expect(bar).toBeVisible();
    await expect(keys).toBeFocused();
    // one click sends the keys, in their order: the last to go down is Del, and the
    // machine has the window again
    await keys.click();
    await kept.getByRole('menuitem', { name: 'ctrl + alt + del' }).click();
    await expect(bar).toHaveCount(0);
    await expect(screen).toBeFocused();
    await expect.poll(() => pixel(page, 5, 5)).toEqual([85, 172, 83]);
    await page.getByRole('button', { name: "open the session's bar" }).click();
    await bar.getByRole('button', { name: 'keys' }).click();
    await page.keyboard.press('End');
    await page.keyboard.press('Enter');
    await expect.poll(() => pixel(page, 5, 5)).toEqual([85, 224, 31]);

    await page.getByRole('button', { name: "open the session's bar" }).click();
    await page.keyboard.press('Escape');
    await expect(bar).toHaveCount(0);
    await expect(screen).toBeFocused();

    // the clipboard: this browser lets no page read it, so the bar's panel has a field
    // for text to the machine and one for text from it
    await page.getByRole('button', { name: "open the session's bar" }).click();
    await bar.getByRole('button', { name: 'clipboard' }).click();
    const panel = page.getByRole('group', { name: 'clipboard' });
    await expect(panel).toContainText(
      "This browser doesn't pass its clipboard on by itself. Paste here what desk-01 should have in its clipboard: text, or a picture, which goes at once.",
    );
    await expect(panel.getByRole('button', { name: 'send' })).toBeDisabled();
    await expect(panel.getByRole('button', { name: 'copy', exact: true })).toBeDisabled();
    await accessible(page);
    await panel.getByLabel('To the machine').fill('from the page');
    await panel.getByRole('button', { name: 'send' }).click();
    await page.keyboard.press('Escape');
    await expect(bar).toHaveCount(0);
    // the stand-in copies what it was handed, in capitals, when the key C goes down:
    // that is what the panel then holds from the machine
    await page.keyboard.press('c');
    await page.getByRole('button', { name: "open the session's bar" }).click();
    await bar.getByRole('button', { name: 'clipboard' }).click();
    await expect(panel.getByRole('textbox', { name: 'From the machine' })).toHaveValue('FROM THE PAGE');
    await expect(panel.getByRole('button', { name: 'copy', exact: true })).toBeEnabled();
    await page.keyboard.press('Escape');
    await expect(bar).toHaveCount(0);
    // a picture that is copied on the machine, on the key P, is what the panel holds then:
    // shown small, with its size said
    await page.keyboard.press('p');
    await page.getByRole('button', { name: "open the session's bar" }).click();
    await bar.getByRole('button', { name: 'clipboard' }).click();
    await expect(panel.getByRole('img', { name: 'a picture of 3 by 2 pixels' })).toBeVisible();
    await expect(panel.getByRole('button', { name: 'copy', exact: true })).toBeEnabled();
    await accessible(page);
    // and a picture that is pasted into the field goes to the machine at once: the
    // stand-in pastes it, and draws its corner on its screen
    await panel.getByLabel('To the machine').evaluate(async (field) => {
      const canvas = new OffscreenCanvas(8, 8);
      const drawn = canvas.getContext('2d')!;
      drawn.fillStyle = 'rgb(200, 100, 50)';
      drawn.fillRect(0, 0, 8, 8);
      const carried = new DataTransfer();
      carried.items.add(new File([await canvas.convertToBlob({ type: 'image/png' })], 'picture.png', { type: 'image/png' }));
      field.dispatchEvent(new ClipboardEvent('paste', { clipboardData: carried, bubbles: true, cancelable: true }));
    });
    await expect(panel.getByText('The picture is in the clipboard of desk-01 now.')).toBeVisible();
    await expect.poll(() => pixel(page, 60, 40)).toEqual([200, 100, 50]);
    await expect.poll(() => pixel(page, 67, 47)).toEqual([200, 100, 50]);
    await page.keyboard.press('Escape');
    await expect(bar).toHaveCount(0);

    // the desktop follows the window: at another size the machine offers its desktop
    // anew, and draws all of it; a key reaches it as before
    await page.setViewportSize({ width: 700, height: 500 });
    await expect.poll(() => screen.evaluate((canvas: HTMLCanvasElement) => [canvas.width, canvas.height])).toEqual([700, 500]);
    await expect.poll(() => pixel(page, 10, 20)).toEqual([30, 100, 70]);
    await expect.poll(() => pixel(page, 690, 490)).toEqual([156, 146, 222]);
    await page.keyboard.press('b');
    await expect.poll(() => pixel(page, 5, 5)).toEqual([85, 207, 48]);
    // and once more, to a larger one: all of that picture is drawn before the session goes on
    await page.setViewportSize({ width: 800, height: 600 });
    await expect.poll(() => screen.evaluate((canvas: HTMLCanvasElement) => [canvas.width, canvas.height])).toEqual([800, 600]);
    await expect.poll(() => pixel(page, 10, 20)).toEqual([30, 100, 70]);
    await expect.poll(() => pixel(page, 790, 590)).toEqual([100, 134, 154]);
    for (const key of ['Control', 'Alt', 'Shift']) await page.keyboard.down(key);
    for (const key of ['Shift', 'Alt', 'Control']) await page.keyboard.up(key);
    await expect(bar).toBeVisible();

    // ending it leads back to the machine
    await bar.getByRole('button', { name: 'end' }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/desk-01`);

    // nothing was asked of anyone but Away, and the browser complained of nothing
    const elsewhere = seen.asked.map((request) => request.url()).filter((url) => !url.startsWith(AWAY_THAT_KEEPS) && !url.startsWith('http://127.0.0.1:18085'));
    expect(elsewhere).toEqual([]);
    expect(seen.complaints).toEqual([]);
  });

  test('a browser that lets the page read its clipboard passes it on by itself, both ways', async ({ page, context }) => {
    await context.grantPermissions(['clipboard-read', 'clipboard-write']);
    // what the page tells the machine the person copied: a key that makes the machine copy
    // is pressed once the machine has it, or the machine copies what it had before, and
    // that is then in the person's clipboard in place of what they copied
    const told: string[] = [];
    page.on('websocket', (socket) =>
      socket.on('framesent', ({ payload }) => {
        if (typeof payload === 'string' && payload.startsWith('{"copied"')) told.push(payload);
      }),
    );
    const machineHas = (text: string) => expect.poll(() => told.some((said) => said.includes(text))).toBe(true);
    await page.goto(`${AWAY_THAT_KEEPS}/machines/desk-01/desktop`);
    await page.getByLabel('Name').fill('CORP\\alex.urban');
    await page.getByLabel('Password').fill('a password that exists for these tests alone');
    await page.evaluate(() => navigator.clipboard.writeText(''));
    await page.getByRole('button', { name: 'sign in' }).click();
    const screen = page.getByRole('application', { name: 'the desktop of desk-01' });
    await expect(screen).toBeFocused();
    await expect.poll(() => pixel(page, 10, 10)).toEqual([241, 242, 243]);

    // what is copied on the machine, on the key C, is in the person's clipboard
    await page.keyboard.press('c');
    await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe('copied on the machine\nin two lines');
    // what the person copies is told to the machine when its screen gets the focus
    // again: the stand-in copies it back in capitals
    await page.getByRole('button', { name: "open the session's bar" }).click();
    const bar = page.getByRole('toolbar', { name: "the session's bar" });
    await bar.getByRole('button', { name: 'clipboard' }).click();
    await expect(page.getByRole('group', { name: 'clipboard' })).toContainText('Text or a picture you copy on one side can be pasted on the other.');
    await accessible(page);
    await page.evaluate(() => navigator.clipboard.writeText('copied by the person'));
    await page.keyboard.press('Escape');
    await expect(screen).toBeFocused();
    await machineHas('copied by the person');
    await expect
      .poll(async () => {
        await page.keyboard.press('c');
        return page.evaluate(() => navigator.clipboard.readText());
      })
      .toBe('COPIED BY THE PERSON');

    // text keeps its formatting: the key H copies some on the machine, and the person's
    // clipboard holds the text and, with it, the text with its formatting
    // a clipboard that changes while it is read holds nothing to read yet: it is read again
    const formatted = () =>
      page.evaluate(async () => {
        try {
          const item = (await navigator.clipboard.read()).find((one) => one.types.includes('text/html'));
          return item ? [await (await item.getType('text/plain')).text(), await (await item.getType('text/html')).text()] : null;
        } catch {
          return null;
        }
      });
    await page.keyboard.press('h');
    await expect.poll(async () => (await formatted())?.[0]).toBe('COPIED BY THE PERSON');
    await expect.poll(async () => (await formatted())?.[1] ?? '').toContain('<b>copied</b> on the machine');
    // and what the person copies with formatting is the machine's to paste with it: the
    // stand-in copies the formatting it was handed back as it was
    await page.getByRole('button', { name: "open the session's bar" }).click();
    await page.evaluate(() =>
      navigator.clipboard.write([
        new ClipboardItem({
          'text/plain': new Blob(['slanted by the person'], { type: 'text/plain' }),
          'text/html': new Blob(['<i>slanted</i> by the person'], { type: 'text/html' }),
        }),
      ]),
    );
    await page.keyboard.press('Escape');
    await expect(screen).toBeFocused();
    await machineHas('slanted by the person');
    await expect
      .poll(async () => {
        await page.keyboard.press('h');
        return (await formatted())?.[0] ?? '';
      })
      .toBe('SLANTED BY THE PERSON');
    await expect.poll(async () => (await formatted())?.[1] ?? '').toContain('<i>slanted</i> by the person');

    // a picture passes the same way: the key P copies one on the machine, of three by
    // two pixels, and it is in the person's clipboard
    const held = () =>
      page.evaluate(async () => {
        try {
          const item = (await navigator.clipboard.read()).find((one) => one.types.includes('image/png'));
          if (!item) return null;
          const picture = await createImageBitmap(await item.getType('image/png'));
          const drawn = new OffscreenCanvas(picture.width, picture.height).getContext('2d')!;
          drawn.drawImage(picture, 0, 0);
          return [picture.width, picture.height, ...drawn.getImageData(0, 0, 1, 1).data.slice(0, 3)];
        } catch {
          return null;
        }
      });
    await page.keyboard.press('p');
    await expect.poll(held).toEqual([3, 2, 10, 20, 30]);
    // what the person copies as a picture is handed to the machine when its screen gets
    // the focus again: the stand-in pastes it at once, and draws its corner on its screen
    await page.getByRole('button', { name: "open the session's bar" }).click();
    await page.evaluate(async () => {
      const canvas = new OffscreenCanvas(8, 8);
      const drawn = canvas.getContext('2d')!;
      drawn.fillStyle = 'rgb(200, 100, 50)';
      drawn.fillRect(0, 0, 8, 8);
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': await canvas.convertToBlob({ type: 'image/png' }) })]);
    });
    await page.keyboard.press('Escape');
    await expect(screen).toBeFocused();
    await expect.poll(() => pixel(page, 60, 40)).toEqual([200, 100, 50]);
    // a picture that is longer than one message to the gateway goes in pieces, and is
    // whole on the machine: one of 200 by 200 pixels in which no two neighbours are alike
    await page.getByRole('button', { name: "open the session's bar" }).click();
    const corner = await page.evaluate(async () => {
      const canvas = new OffscreenCanvas(200, 200);
      const drawn = canvas.getContext('2d')!;
      const pixels = drawn.createImageData(200, 200);
      let now = 12345;
      for (let nth = 0; nth < pixels.data.length; nth += 1) {
        now = (Math.imul(now, 1103515245) + 12345) >>> 0;
        pixels.data[nth] = nth % 4 === 3 ? 255 : now >>> 24;
      }
      drawn.putImageData(pixels, 0, 0);
      const picture = await canvas.convertToBlob({ type: 'image/png' });
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': picture })]);
      return [picture.size > 100_000, ...pixels.data.slice(0, 3)];
    });
    expect(corner[0]).toBe(true);
    await page.keyboard.press('Escape');
    await expect(screen).toBeFocused();
    await expect.poll(() => pixel(page, 60, 40)).toEqual(corner.slice(1));
    // the stand-in copies what it was handed: that picture is the person's again, and
    // is not handed back to the machine a second time
    await page.keyboard.press('p');
    await expect.poll(async () => (await held())?.slice(0, 2)).toEqual([200, 200]);
    // a picture of what the session shows is taken by Away itself, with a button of the panel
    await page.getByRole('button', { name: "open the session's bar" }).click();
    await bar.getByRole('button', { name: 'clipboard' }).click();
    await page.getByRole('group', { name: 'clipboard' }).getByRole('button', { name: 'copy a picture of the screen' }).click();
    await expect(page.getByText('A picture of the screen is in your clipboard now.')).toBeVisible();
    // its corner holds the mark of the key that went down last on the machine
    await expect.poll(held).toEqual([200, 120, 85, 230, 25]);
    await page.keyboard.press('Escape');
    await page.keyboard.press('Escape');

    await page.getByRole('button', { name: "open the session's bar" }).click();
    await bar.getByRole('button', { name: 'end' }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/desk-01`);
  });

  test('files that are copied on the machine are listed in the clipboard panel, and are downloaded one by one or all as one zip', async ({ page }) => {
    const seen = watch(page);
    await page.goto(`${AWAY_THAT_KEEPS}/machines/desk-01/desktop`);
    await page.getByLabel('Name').fill('CORP\\alex.urban');
    await page.getByLabel('Password').fill('a password that exists for these tests alone');
    await page.getByRole('button', { name: 'sign in' }).click();
    const screen = page.getByRole('application', { name: 'the desktop of desk-01' });
    await expect(screen).toBeFocused();
    await expect.poll(() => pixel(page, 10, 10)).toEqual([241, 242, 243]);

    // the key F copies files on the machine. They reach no clipboard of a browser's: a
    // line at the foot says that they are there, and leads to the panel that lists them
    await page.keyboard.press('f');
    const notice = page.getByRole('status').filter({ hasText: '2 files were copied on desk-01.' });
    await expect(notice).toBeVisible();
    await notice.getByRole('button', { name: 'show' }).click();
    await expect(notice).toHaveCount(0);
    const panel = page.getByRole('group', { name: 'clipboard' });
    const files = panel.getByRole('list', { name: 'From the machine' }).getByRole('listitem');
    await expect(files).toHaveText([/^notes\.txt11 bytes/, 'folder/', /^folder\/data\.bin300 KB/]);
    await accessible(page);

    // one file is downloaded as it is, under its own name
    const text = (bytes: Uint8Array) => new TextDecoder().decode(bytes);
    const [one] = await Promise.all([page.waitForEvent('download'), panel.getByRole('button', { name: 'download notes.txt' }).click()]);
    expect(one.suggestedFilename()).toBe('notes.txt');
    expect(text(readFileSync(await one.path()))).toBe('hello files');
    await expect(panel.getByText('notes.txt is in your downloads now.')).toBeVisible();
    // one that is longer than a piece comes in several, and is whole
    const [large] = await Promise.all([page.waitForEvent('download'), panel.getByRole('button', { name: 'download data.bin' }).click()]);
    expect(large.suggestedFilename()).toBe('data.bin');
    const held = readFileSync(await large.path());
    expect(held.byteLength).toBe(300_000);
    expect(held.every((byte, nth) => byte === nth % 251)).toBe(true);

    // all of them go into one ZIP file, as they are, with the folder they lie in
    const [all] = await Promise.all([page.waitForEvent('download'), panel.getByRole('button', { name: 'download all as one zip' }).click()]);
    expect(all.suggestedFilename()).toBe('files from desk-01.zip');
    const zip = readFileSync(await all.path());
    expect(zip.byteLength).toBe(300_323);
    expect([text(zip.subarray(30, 39)), text(zip.subarray(39, 50)), text(zip.subarray(80, 87)), text(zip.subarray(117, 132))]).toEqual([
      'notes.txt',
      'hello files',
      'folder/',
      'folder/data.bin',
    ]);
    expect(zip.subarray(132, 300_132).every((byte, nth) => byte === nth % 251)).toBe(true);
    // its end says how many files it holds, how long their list is, and where it begins
    const end = new DataView(zip.buffer, zip.byteOffset + zip.byteLength - 22, 22);
    expect([end.getUint32(0, true), end.getUint16(10, true), end.getUint32(12, true), end.getUint32(16, true)]).toEqual([0x06054b50, 3, 169, 300_132]);
    // and the sum it keeps of the first file is the one such a file has of these bytes
    expect(new DataView(zip.buffer, zip.byteOffset).getUint32(14, true)).toBe(0x3108409f);
    await expect(panel.getByText('files from desk-01.zip is in your downloads now.')).toBeVisible();

    // text that is copied on the machine afterwards is what the panel holds then: a
    // click on the machine's screen puts the bar away, and the keys are the machine's again
    await screen.click({ position: await placeOn(screen, 20, 100) });
    await expect(screen).toBeFocused();
    await page.keyboard.press('c');
    await page.getByRole('button', { name: "open the session's bar" }).click();
    const bar = page.getByRole('toolbar', { name: "the session's bar" });
    await bar.getByRole('button', { name: 'clipboard' }).click();
    // the list of the files goes first, and the field for text is there in its place
    await expect(files).toHaveCount(0);
    await expect(panel.getByRole('textbox', { name: 'From the machine' })).toHaveValue('copied on the machine\nin two lines');
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: "open the session's bar" }).click();
    await bar.getByRole('button', { name: 'end' }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/desk-01`);
    expect(seen.complaints).toEqual([]);
  });

  test("files of one's own are given to a Windows machine with the panel's button or by dropping them on the session, and the machine pastes them", async ({ page }) => {
    const seen = watch(page);
    await page.goto(`${AWAY_THAT_KEEPS}/machines/desk-01/desktop`);
    await page.getByLabel('Name').fill('CORP\\alex.urban');
    await page.getByLabel('Password').fill('a password that exists for these tests alone');
    await page.getByRole('button', { name: 'sign in' }).click();
    const screen = page.getByRole('application', { name: 'the desktop of desk-01' });
    await expect(screen).toBeFocused();
    await expect.poll(() => pixel(page, 10, 10)).toEqual([241, 242, 243]);
    const bar = page.getByRole('toolbar', { name: "the session's bar" });
    const panel = page.getByRole('group', { name: 'clipboard' });

    // two files are chosen with the panel's button: a small one, and one that is longer
    // than what the machine asks for at once and than a message to the gateway
    await page.getByRole('button', { name: "open the session's bar" }).click();
    await bar.getByRole('button', { name: 'clipboard' }).click();
    await expect(panel.getByRole('button', { name: 'add files' })).toBeVisible();
    await panel.locator('input[type=file]').evaluate((chosen: HTMLInputElement) => {
      const carried = new DataTransfer();
      carried.items.add(new File(['a report'], 'report.txt'));
      carried.items.add(new File([new Uint8Array(150_000).map((_, nth) => nth % 239)], 'data.bin'));
      chosen.files = carried.files;
      chosen.dispatchEvent(new Event('change', { bubbles: true }));
    });
    // the machine is told their names and their sizes, and the panel says so
    await expect(panel.getByText('2 files are in the clipboard of desk-01 now. Paste them there.')).toBeVisible();
    await expect(panel.getByRole('list', { name: 'files for desk-01' }).getByRole('listitem')).toHaveText([/^report\.txt8 bytes$/, /^data\.bin150 KB$/]);
    await accessible(page);
    // the stand-in pastes them at once: it asks for what is in each, a piece at a time,
    // which is read off this device, and draws a mark once it has both
    await expect.poll(() => pixel(page, 95, 45)).toEqual([153, 2, 119]);

    // it copies what it was handed, on the key F: the same files are there to download,
    // and what was in the long one came whole
    await screen.click({ position: await placeOn(screen, 20, 100) });
    await page.keyboard.press('f');
    const notice = page.getByRole('status').filter({ hasText: 'files were copied on desk-01.' });
    await notice.getByRole('button', { name: 'show' }).click();
    await expect(panel.getByRole('list', { name: 'From the machine' }).getByRole('listitem')).toHaveText([/^report\.txt8 bytes/, /^data\.bin150 KB/]);
    const [back] = await Promise.all([page.waitForEvent('download'), panel.getByRole('button', { name: 'download data.bin' }).click()]);
    const held = readFileSync(await back.path());
    expect(held.byteLength).toBe(150_000);
    expect(held.every((byte, nth) => byte === nth % 239)).toBe(true);
    // taken back, they are no longer the machine's to paste
    await panel.getByRole('button', { name: 'take them back' }).click();
    await expect(panel.getByRole('list', { name: 'files for desk-01' })).toHaveCount(0);

    // a file that is dropped on the session is given the same way: a line at the foot
    // says that the machine has it
    await screen.click({ position: await placeOn(screen, 20, 100) });
    await screen.evaluate((canvas) => {
      const carried = new DataTransfer();
      carried.items.add(new File(['dropped on the session'], 'dropped.txt'));
      canvas.dispatchEvent(new DragEvent('drop', { dataTransfer: carried, bubbles: true, cancelable: true }));
    });
    await expect(page.getByRole('status').filter({ hasText: 'A file is in the clipboard of desk-01 now. Paste it there.' })).toBeVisible();
    await expect.poll(() => pixel(page, 95, 45)).toEqual([153, 1, 119]);

    await page.getByRole('button', { name: "open the session's bar" }).click();
    await bar.getByRole('button', { name: 'end' }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/desk-01`);
    expect(seen.complaints).toEqual([]);
  });

  test('a desktop whose connection drops is opened again by itself, and a card says so after two seconds', async ({ page }) => {
    // the session's connection goes through the test, so that the test can cut it and
    // say what a gateway says when it stops
    const connections: { cut: () => void; says: (text: string) => void }[] = [];
    await page.routeWebSocket(/\/session$/, (browser) => {
      const gateway = browser.connectToServer();
      connections.push({
        cut: () => {
          browser.close();
          gateway.close();
        },
        says: (text) => browser.send(text),
      });
    });
    const signIn = async () => {
      await page.getByLabel('Name').fill('CORP\\alex.urban');
      await page.getByLabel('Password').fill('a password that exists for these tests alone');
      await page.getByRole('button', { name: 'sign in' }).click();
    };
    await page.goto(`${AWAY_THAT_KEEPS}/machines/desk-01/desktop`);
    await signIn();
    const screen = page.getByRole('application', { name: 'the desktop of desk-01' });
    await expect(screen).toBeFocused();
    await expect.poll(() => pixel(page, 10, 10)).toEqual([241, 242, 243]);
    const card = page.getByRole('alert');
    await expect(card).toHaveCount(0);

    // the connection drops while Away is not there: the page tries again and again, and
    // after two seconds a card over the last picture says so
    let tried = 0;
    await page.route('**/api/sessions?*', (route) => {
      tried += 1;
      return route.fulfill({ status: 503, body: 'not now' });
    });
    connections[0]!.cut();
    await expect(card.getByRole('heading', { name: 'connection lost' })).toBeVisible();
    await expect(card).toContainText(/Trying again, for the (second|third|fourth) time\. Your desktop is still running on desk-01\./);
    await expect(screen).toBeVisible();
    await accessible(page);
    // try now doesn't wait for the next try: Away is asked at once
    const before = tried;
    await card.getByRole('button', { name: 'try now' }).click();
    await expect.poll(() => tried).toBeGreaterThan(before);
    // once Away is there again the desktop comes back: a machine where people type asks again
    await page.unroute('**/api/sessions?*');
    await card.getByRole('button', { name: 'try now' }).click();
    await expect(page.getByText('desk-01 asks for a name and a password')).toBeVisible({ timeout: 20000 });
    await signIn();
    await expect(screen).toBeFocused();
    await expect(card).toHaveCount(0);
    await expect.poll(() => pixel(page, 10, 10)).toEqual([241, 242, 243]);

    // a gateway that stops, as when Away is updated, says so: the card says it too, and
    // leave gives up and shows the machine's page
    await page.route('**/api/sessions?*', (route) => route.fulfill({ status: 503, body: 'not now' }));
    connections[connections.length - 1]!.says('{"ended":"updating"}');
    await expect(card).toContainText('Away is being updated. Your desktop comes back by itself.');
    await card.getByRole('button', { name: 'leave' }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/desk-01`);
  });

  test('a desktop that is opened in another tab is there, and the tab it was in says where it went', async ({ page, context }) => {
    const open = async (tab: Page) => {
      await tab.getByLabel('Name').fill('CORP\\alex.urban');
      await tab.getByLabel('Password').fill('a password that exists for these tests alone');
      await tab.getByRole('button', { name: 'sign in' }).click();
      await expect(tab.getByRole('application', { name: 'the desktop of desk-01' })).toBeVisible();
    };
    await page.goto(`${AWAY_THAT_KEEPS}/machines/desk-01/desktop`);
    await open(page);
    // the same desktop is opened in another tab, as on another device: it is there now
    const other = await context.newPage();
    await other.goto(`${AWAY_THAT_KEEPS}/machines/desk-01/desktop`);
    await open(other);
    await expect(page.getByRole('heading', { name: 'this desktop is open somewhere else' })).toBeVisible();
    await expect(page.getByText('You opened desk-01 in another window or on another device. A desktop is in one place at a time.')).toBeVisible();
    await expect(page.getByRole('application')).toHaveCount(0);
    await accessible(page);

    // bring it here: the machine asks, as where people type, and the other tab says where the desktop went
    await page.getByRole('button', { name: 'bring it here' }).click();
    await open(page);
    await expect(other.getByRole('heading', { name: 'this desktop is open somewhere else' })).toBeVisible();
    await expect(other.getByRole('button', { name: 'bring it here' })).toBeVisible();
    await other.close();
    await page.getByRole('button', { name: "open the session's bar" }).click();
    await page.getByRole('toolbar', { name: "the session's bar" }).getByRole('button', { name: 'end' }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/desk-01`);
  });

  test("a farm's desktop opens on the machine its broker names, and a broker that names another machine is not followed", async ({ page }) => {
    const seen = watch(page);
    // a farm's desktop is opened by a click on its tile, as a machine's is
    await page.goto(`${AWAY_THAT_KEEPS}/machines`);
    await page.getByRole('link', { name: /^Farm Desk/ }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/Farm%20Desk/desktop`);
    await expect(page.getByText("Farm Desk asks for a name and a password. Away passes them on and doesn't keep them.")).toBeVisible();
    const steps = page.getByRole('list', { name: 'the steps to Farm Desk' }).getByRole('listitem');
    await expect(steps).toHaveText([/^Reaching Farm Desk$/, /^Checking that it is Farm Desk$/, /^Signing in on Farm Desk/, /^Waiting for its first picture$/]);
    await page.getByLabel('Name').fill('CORP\\alex.urban');
    await page.getByLabel('Password').fill('a password that exists for these tests alone');
    await page.getByRole('button', { name: 'sign in' }).click();

    // the screen is that of the machine the broker named, and it takes the pointer
    const screen = page.getByRole('application', { name: 'the desktop of Farm Desk' });
    await expect(screen).toBeVisible();
    await expect.poll(() => pixel(page, 10, 10)).toEqual([241, 242, 243]);
    await expect.poll(() => pixel(page, 60, 20)).toEqual([80, 60, 40]);
    await screen.click({ position: await placeOn(screen, 50, 60) });
    await expect.poll(() => pixel(page, 55, 65)).toEqual([224, 64, 32]);
    await page.getByRole('button', { name: "open the session's bar" }).click();
    await page.getByRole('toolbar', { name: "the session's bar" }).getByRole('button', { name: 'end' }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/Farm%20Desk`);
    // its page offers the desktop, and says nothing of what Away doesn't open
    await expect(page.getByRole('link', { name: 'Windows desktop' })).toBeVisible();
    await expect(page.getByRole('region', { name: 'about this machine' })).toContainText('CollectionDesks');
    await expect(page.getByText("It doesn't open shells yet.")).toHaveCount(0);

    // a broker that sends Away on to a machine which is not among those named for the collection
    await page.goto(`${AWAY_THAT_KEEPS}/machines/Lost%20Desk/desktop`);
    await page.getByLabel('Name').fill('CORP\\alex.urban');
    await page.getByLabel('Password').fill('a password that exists for these tests alone');
    await page.getByRole('button', { name: 'sign in' }).click();
    await expect(page.getByRole('alert')).toHaveText("Its farm sent Away on to a machine that isn't among those named for it, so Away doesn't connect there.");
    await expect(page.getByRole('button', { name: 'try again' })).toHaveCount(0);
    await page.getByText('details', { exact: true }).click();
    await expect(page.locator('.dtl p')).toContainText("which the files don't name for the collection");
    await accessible(page);
    expect(seen.complaints).toEqual([]);
  });

  test('what a person left running on the machines of a farm is on home and on the sessions page, and a click picks it up', async ({ page }) => {
    const { asked } = watch(page);
    // the server says what the machines of a farm hold for the person: here, as a farm
    // would, with an icon the server has
    await page.goto('/');
    await expect(page.getByRole('link', { name: /^Ledger/ })).toBeVisible();
    const icon = await page.evaluate(async () => {
      const told = (await (await fetch('/api/machines')).json()) as { machines: { programs: { name: string; icon: string | null }[] }[] };
      return told.machines.flatMap((machine) => machine.programs).find((program) => program.name === 'Ledger')?.icon ?? null;
    });
    expect(icon).not.toBeNull();
    const left = {
      sessions: [
        {
          farm: 'Work Resources',
          machine: 'apps-01',
          picks_up: true,
          in_use: false,
          since: Math.floor(Date.now() / 1000) - 600,
          programs: [
            { name: 'Books', icon: null },
            { name: 'Ledger', icon },
          ],
        },
        { farm: 'Work Resources', machine: 'Desktops', picks_up: false, in_use: true, since: null, programs: [] },
      ],
    };
    await page.route('**/api/sessions', (route) => (route.request().method() === 'GET' ? route.fulfill({ json: left }) : route.fallback()));

    // on home they come first, each named for what it is: the programs, or a desktop
    await page.goto('/');
    const section = page.getByRole('region', { name: 'left running 2' });
    const apps = section.getByRole('link', { name: /^Apps/ });
    await expect(apps).toHaveAttribute('href', '/machines/apps-01/apps');
    await expect(apps).toContainText(/Work Resources · left at \d\d:\d\d/);
    await expect(apps).toContainText('Books, Ledger');
    await expect.poll(() => apps.getByTitle('Ledger').evaluate((picture: HTMLImageElement) => picture.naturalWidth)).toBeGreaterThan(0);
    const desktop = section.getByRole('link', { name: /^Desktop/ });
    await expect(desktop).toHaveAttribute('href', '/machines/Desktops/desktop');
    await expect(desktop).toContainText('Work Resources · open on another device');
    await accessible(page);
    // what is looked for is what matches it, and nothing else
    await page.getByRole('searchbox').fill('Ledger');
    await expect(section).toHaveCount(0);
    // a farm called Apps is not said a second time on the card that is
    left.sessions[0]!.farm = 'Apps';
    await page.goto('/');
    await expect(apps.locator('.sub')).toHaveText(/^left at /);

    // and so they are on the page of the sessions, where a click picks the programs up
    // where they were left: no program is asked for
    await page.goto(`${AWAY_THAT_KEEPS}/sessions`);
    await page.getByRole('region', { name: 'left running 2' }).getByRole('link', { name: /^Apps/ }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/apps-01/apps`);
    await expect(page).toHaveTitle('Apps · away');
    await expect(page.getByRole('heading', { level: 1, name: 'Apps' })).toBeVisible();
    await expect(page.getByText('left running on apps-01')).toBeVisible();
    await expect(page.getByText("apps-01 asks for a name and a password. Away passes them on and doesn't keep them.")).toBeVisible();
    await accessible(page);
    const opened = asked.filter((request) => request.method() === 'POST' && request.url().includes('/api/sessions'));
    expect(opened.map((request) => new URL(request.url()).search)).toEqual(['?machine=apps-01&picks_up=1']);
  });

  test('a session of programs has one address: the program goes with the click, and a reload picks the session up', async ({ page }) => {
    const { asked } = watch(page);
    const opened = () =>
      asked.filter((request) => request.method() === 'POST' && request.url().includes('/api/sessions')).map((request) => new URL(request.url()).search);
    // a program is opened by a click on it, and the address is the session's, not the program's
    await page.goto(`${AWAY_THAT_KEEPS}/programs`);
    await page.getByRole('link', { name: /^Books/ }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/apps-01/apps`);
    await expect(page.getByRole('heading', { level: 1, name: 'Books' })).toBeVisible();
    await page.getByLabel('Name').fill('CORP\\alex.urban');
    await page.getByLabel('Password').fill('a password that exists for these tests alone');
    await page.getByRole('button', { name: 'sign in' }).click();
    await expect(page.getByRole('application', { name: 'the windows of Books' })).toBeVisible();
    expect(opened()).toEqual(['?machine=apps-01&program=Books']);

    // a reload picks up the session as it is, and starts nothing
    await page.reload();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/apps-01/apps`);
    await expect(page.getByRole('heading', { level: 1, name: 'Apps' })).toBeVisible();
    await expect(page.getByText('left running on apps-01')).toBeVisible();
    expect(opened()).toEqual(['?machine=apps-01&program=Books', '?machine=apps-01&picks_up=1']);

    // the addresses that named a program, or what was left running, give way to the session's
    await page.goto(`${AWAY_THAT_KEEPS}/machines/apps-01/programs/Wages`);
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/apps-01/apps`);
    await expect(page.getByRole('heading', { level: 1, name: 'Wages' })).toBeVisible();
    await page.goto(`${AWAY_THAT_KEEPS}/machines/apps-01/left-running`);
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/apps-01/apps`);
    await expect(page.getByRole('heading', { level: 1, name: 'Apps' })).toBeVisible();
    expect(opened().slice(2)).toEqual(['?machine=apps-01&program=Wages', '?machine=apps-01&picks_up=1']);

    // where the farm's machines say nothing is left running there, the machine's page shows
    // in the session's place, and the back button leads to the page before
    await page.route('**/api/sessions?*', (route) =>
      route.request().method() === 'POST' && route.request().url().includes('picks_up=1')
        ? route.fulfill({ status: 404, contentType: 'text/plain', body: 'Nothing is left running there for you.\n' })
        : route.fallback(),
    );
    await page.goto(`${AWAY_THAT_KEEPS}/sessions`);
    await page.goto(`${AWAY_THAT_KEEPS}/machines/apps-01/apps`);
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/apps-01`);
    await expect(page.getByRole('region', { name: 'programs 2' })).toBeVisible();
    await page.goBack();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/sessions`);
    await accessible(page);
  });

  test("a program opens in a window of its own on Away's ground, beside a rail that is its taskbar", async ({ page }) => {
    const seen = watch(page);
    // a program is opened by a click on it
    await page.goto(`${AWAY_THAT_KEEPS}/programs`);
    await page.getByRole('link', { name: /^Books/ }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/apps-01/apps`);
    await expect(page).toHaveTitle('Books · away');
    await expect(page.getByRole('heading', { level: 1, name: 'Books' })).toBeVisible();
    await expect(page.getByText('program on apps-01')).toBeVisible();
    await expect(page.getByText("apps-01 asks for a name and a password. Away passes them on and doesn't keep them.")).toBeVisible();
    await accessible(page);
    await page.getByLabel('Name').fill('CORP\\alex.urban');
    await page.getByLabel('Password').fill('a password that exists for these tests alone');
    await page.getByRole('button', { name: 'sign in' }).click();

    // the window is where the machine has it on its desktop, and what is around it is not the machine's
    const screen = page.getByRole('application', { name: 'the windows of Books' });
    await expect(screen).toBeVisible();
    await expect.poll(() => pixel(page, 25, 15)).toEqual([241, 242, 243]);
    await expect.poll(() => pixel(page, 175, 105)).not.toEqual([0, 0, 0]);
    expect([await pixel(page, 5, 5), await pixel(page, 190, 115)]).toEqual([
      [0, 0, 0],
      [0, 0, 0],
    ]);
    const part = page.locator('#seen-parts rect');
    await expect(part).toHaveCount(1);
    expect(await part.evaluate((rect) => ['x', 'y', 'width', 'height'].map((name) => Number(rect.getAttribute(name)).toFixed(3)))).toEqual(['0.100', '0.083', '0.800', '0.833']);
    // only the window takes the pointer: beside it is Away's ground
    const hit = (x: number, y: number) =>
      screen.evaluate((canvas: HTMLCanvasElement, [x, y]) => {
        const shown = canvas.getBoundingClientRect();
        return document.elementFromPoint(shown.left + x!, shown.top + y!) === canvas;
      }, [x, y]);
    expect([await hit(25, 15), await hit(5, 5)]).toEqual([true, false]);
    await screen.click({ position: await placeOn(screen, 50, 60) });
    await expect.poll(() => pixel(page, 55, 65)).toEqual([224, 64, 32]);

    // a program's rail stands always, as a taskbar: no handle to open, Away's mark at its
    // top, the windows as their own icons, each brought to the front or closed, and at its
    // foot the keyboard the machine types as and the time
    const bar = page.getByRole('toolbar', { name: "the session's bar" });
    await expect(page.getByRole('button', { name: "open the session's bar" })).toHaveCount(0);
    const mark = bar.getByRole('button', { name: 'open a program' });
    await expect(mark).toBeVisible();
    // the program's picture is the space beside the rail, not under it
    const box = await screen.boundingBox();
    expect(box && box.x).toBeGreaterThanOrEqual(56);
    const windows = bar.getByRole('list', { name: 'windows' }).getByRole('listitem');
    await expect(windows).toHaveCount(1);
    const front = windows.getByRole('button', { name: 'bring to the front: ledger' });
    await expect(front).toBeVisible();
    await expect(front).toHaveAttribute('aria-current', 'true');
    await marked(bar, front);
    // the icon is the one the machine gave the window: blue, 32 pixels square, in a frame that covers nothing
    const icon = (x: number, y: number) =>
      front.locator('canvas').evaluate(
        (drawn: HTMLCanvasElement, [x, y]) => {
          // read from a copy, which is read once
          const copy = document.createElement('canvas');
          [copy.width, copy.height] = [drawn.width, drawn.height];
          const context = copy.getContext('2d', { willReadFrequently: true })!;
          context.drawImage(drawn, 0, 0);
          return [drawn.width, ...context.getImageData(x!, y!, 1, 1).data];
        },
        [x, y],
      );
    await expect.poll(() => icon(16, 16)).toEqual([32, 0x25, 0x63, 0xeb, 255]);
    expect(await icon(0, 0)).toEqual([32, 0, 0, 0, 0]);
    await expect(bar.locator('.lang [aria-hidden="true"]')).toHaveText('EN');
    await expect(bar.getByText('the keyboard: English (United States)')).toBeAttached();
    await expect(bar.getByLabel('the time on your device')).toHaveText(/^\d\d:\d\d/);
    // nothing in the rail is wider than the rail: it never scrolls sideways
    for (const part of [bar, bar.getByRole('list', { name: 'windows' })]) {
      expect(await part.evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
    }
    await accessible(page);

    // the mark lists the machine's programs: one opens in the same session, in a window of its own
    await mark.click();
    const launcher = bar.getByRole('group', { name: 'programs of apps-01' });
    await expect(launcher.getByRole('button')).toHaveText(['Books', 'Wages', 'other machines']);
    await accessible(page);
    await launcher.getByRole('button', { name: 'Books' }).click();
    await expect(launcher).toHaveCount(0);
    await expect(windows).toHaveCount(2);
    // the windows keep the order they came in, as on a taskbar: the new one is in front, below the first
    await expect(windows.nth(1).getByRole('button')).toHaveAttribute('aria-current', 'true');
    // one brought to the front keeps its place, and the window has the keys
    await windows.nth(0).getByRole('button').click();
    await expect(windows.nth(0).getByRole('button')).toHaveAttribute('aria-current', 'true');
    await expect(windows.nth(1).getByRole('button')).not.toHaveAttribute('aria-current');
    await expect(screen).toBeFocused();
    // there is no cross to close a window: a window is closed as the program closes it
    await expect(bar.getByRole('button', { name: /^close/ })).toHaveCount(0);
    // one the machine doesn't start says so there, and the session goes on
    await mark.click();
    await launcher.getByRole('button', { name: 'Wages' }).click();
    await expect(launcher.getByRole('alert')).toHaveText("Wages didn't start on apps-01.");
    // why not, as the machine says it, is behind "details"
    const why = launcher.getByText('the machine does not let this program be started: it is not among those it publishes (its own code 0x00000002)');
    await expect(why).toBeHidden();
    await launcher.getByText('details').click();
    await expect(why).toBeVisible();
    await accessible(page);
    await expect(screen).toBeVisible();
    // a machine with more programs than the window is high: the list turns within the window, and
    // what didn't start and the way to the other machines stay in view. The rows are put in here
    // and measured in the same breath, so that the page draws nothing in between
    const many = await launcher.evaluate((panel) => {
      const list = panel.querySelector('ul')!;
      const added = Array.from({ length: 30 }, () => list.appendChild(list.firstElementChild!.cloneNode(true)));
      const inView = (part: Element) => {
        const box = part.getBoundingClientRect();
        return box.top >= 0 && box.bottom <= window.innerHeight;
      };
      const said = {
        panel: inView(panel),
        alert: inView(panel.querySelector('[role="alert"]')!),
        details: inView(panel.querySelector('details')!),
        more: inView(panel.querySelector('.more')!),
        turns: list.scrollHeight > list.clientHeight,
      };
      for (const row of added) list.removeChild(row);
      return { ...said, turnsWithoutThem: list.scrollHeight > list.clientHeight };
    });
    expect(many).toEqual({ panel: true, alert: true, details: true, more: true, turns: true, turnsWithoutThem: false });
    await page.keyboard.press('Escape');
    await expect(launcher).toHaveCount(0);
    await expect(mark).toBeFocused();

    // the icons the programs put in the tray are behind a button at the rail's foot
    const trayButton = bar.getByRole('button', { name: 'the tray' });
    await trayButton.click();
    const tray = bar.getByRole('group', { name: 'the tray of apps-01' });
    await expect(tray.getByRole('button', { name: 'ledger' })).toBeVisible();
    await accessible(page);
    await tray.getByRole('button', { name: 'ledger' }).click({ button: 'right' });
    await expect(tray).toHaveCount(0);
    await expect(screen).toBeFocused();

    // a program that brings itself up to date closes its windows, and the machine asks on a
    // desktop of its own whether it may be changed: all of the picture shows and takes the
    // pointer, and the session waits for the person's answer
    const shares = () => part.evaluate((rect) => ['x', 'y', 'width', 'height'].map((name) => Number(rect.getAttribute(name)).toFixed(3)));
    await page.keyboard.press('u');
    await expect(windows).toHaveCount(0);
    await expect.poll(shares).toEqual(['0.000', '0.000', '1.000', '1.000']);
    await expect.poll(() => pixel(page, 5, 5)).not.toEqual([0, 0, 0]);
    expect(await hit(5, 5)).toBe(true);
    // the person says yes: the program opens again, and only its window shows
    await page.keyboard.press('y');
    await expect(windows).toHaveCount(1);
    await expect.poll(shares).toEqual(['0.100', '0.083', '0.800', '0.833']);
    expect(await hit(5, 5)).toBe(false);

    // the windows have the window's room: a window of another size is a desktop of that size, beside the rail
    await page.setViewportSize({ width: 1000, height: 700 });
    await expect.poll(() => screen.evaluate((canvas: HTMLCanvasElement) => [canvas.width, canvas.height]), { timeout: 10000 }).toEqual([944, 700]);

    // ending the session leaves the programs running on the machine, and leads back to it
    await bar.getByRole('button', { name: 'end' }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/apps-01`, { timeout: 15000 });
    // its page offers the desktop and each program, and says nothing of what Away doesn't open
    await expect(page.getByRole('region', { name: 'programs 2' }).getByRole('link')).toHaveText(['Books', 'Wages']);
    await expect(page.getByText("It doesn't open shells yet.")).toHaveCount(0);

    // a program the machine doesn't let be started says so, with the machine's reason behind it
    await page.getByRole('region', { name: 'programs 2' }).getByRole('link', { name: 'Wages' }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/apps-01/apps`);
    await page.getByLabel('Name').fill('CORP\\alex.urban');
    await page.getByLabel('Password').fill('a password that exists for these tests alone');
    await page.getByRole('button', { name: 'sign in' }).click();
    await expect(page.getByRole('alert')).toHaveText("It took the sign-in and didn't start the program.");
    await page.getByText('details', { exact: true }).click();
    await expect(page.locator('.dtl p')).toContainText('it is not among those it publishes');
    await accessible(page);
    expect(seen.complaints).toEqual([]);
  });

  test('a desktop over VNC that was quiet and shows nothing at once as the person comes back says that it is waking up', async ({ page }) => {
    await page.clock.install();
    await page.goto(`${AWAY_THAT_KEEPS}/machines/mac-01/desktop`);
    await page.getByLabel('Password').fill('a desktop');
    await page.getByRole('button', { name: 'sign in' }).click();
    const screen = page.getByRole('application', { name: 'the desktop of mac-01' });
    await expect.poll(() => pixel(page, 10, 10)).toEqual([241, 242, 243]);
    const box = (await screen.boundingBox())!;
    // quiet for half a minute, and then the pointer moves: the stand-in shows nothing new
    // for a move, as a Mac whose display went to sleep shows nothing until it is awake
    await page.clock.fastForward(30_000);
    await page.mouse.move(box.x + 40, box.y + 40);
    await page.mouse.move(box.x + 42, box.y + 41);
    await page.clock.fastForward(1_000);
    const waking = page.getByRole('status').filter({ hasText: 'mac-01 is waking up…' });
    await expect(waking).toBeVisible();
    await accessible(page);
    // a click draws a mark on the stand-in's screen: something new, and the line is gone
    await page.mouse.click(box.x + 50, box.y + 60);
    await expect(waking).toBeHidden();
    // what goes on while the picture changes says nothing
    await page.mouse.move(box.x + 60, box.y + 70);
    await page.clock.fastForward(1_000);
    await expect(waking).toBeHidden();
  });

  test("a Mac's desktop opens over VNC with the password of its desktop, takes keys by what they write, and scrolls as far as the wheel turns", async ({ page }) => {
    const seen = watch(page);
    // a Mac's desktop is opened by a click on its tile, as any desktop
    await page.goto(`${AWAY_THAT_KEEPS}/machines`);
    await page.getByRole('link', { name: /^mac-01/ }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/mac-01/desktop`);
    await expect(page.getByRole('heading', { level: 1, name: 'mac-01' })).toBeVisible();
    await expect(page.getByText('Mac desktop')).toBeVisible();

    // such a machine shows nothing of itself to check, and asks for the password of its desktop alone
    const steps = page.getByRole('list', { name: 'the steps to mac-01' }).getByRole('listitem');
    await expect(page.getByText("mac-01 asks for the password of its desktop. Away passes it on and doesn't keep it.")).toBeVisible();
    await expect(steps).toHaveText([/^Reaching mac-01$/, /^Signing in on mac-01/, /^Waiting for its first picture$/]);
    await expect(steps.nth(1)).toHaveAttribute('aria-current', 'step');
    await expect(page.getByLabel('Name')).toHaveCount(0);
    await expect(page.getByLabel('Password')).toBeFocused();
    await expect(page.getByRole('button', { name: 'sign in' })).toBeDisabled();
    await accessible(page);
    // a password the machine doesn't take is asked for again
    await page.getByLabel('Password').fill('another');
    await page.getByLabel('Password').press('Enter');
    await expect(page.getByRole('alert')).toHaveText("mac-01 didn't accept that password.");
    await expect(page.getByLabel('Password')).toHaveValue('');
    await page.getByLabel('Password').fill('a desktop');
    await page.getByRole('button', { name: 'sign in' }).click();

    // the machine's screen, pixel for pixel
    const screen = page.getByRole('application', { name: 'the desktop of mac-01' });
    await expect(screen).toBeVisible();
    await expect(screen).toBeFocused();
    await expect.poll(() => pixel(page, 10, 10)).toEqual([241, 242, 243]);
    await expect.poll(() => pixel(page, 60, 20)).toEqual([80, 60, 40]);
    expect(await screen.evaluate((canvas: HTMLCanvasElement) => [canvas.width, canvas.height])).toEqual([200, 120]);
    // such a desktop keeps the size its machine gives it: its picture is fitted to the
    // window, larger than it is here, and keeps its shape, with the rest left empty
    expect(await screen.boundingBox()).toEqual({ x: 0, y: 16, width: 1280, height: 768 });
    await page.setViewportSize({ width: 700, height: 500 });
    await expect.poll(() => screen.boundingBox()).toEqual({ x: 0, y: 40, width: 700, height: 420 });
    // and smaller than it is, in a window that is narrower than the machine's screen
    await page.setViewportSize({ width: 160, height: 500 });
    await expect.poll(() => screen.boundingBox()).toEqual({ x: 0, y: 202, width: 160, height: 96 });
    await page.setViewportSize({ width: 1280, height: 800 });
    await expect.poll(() => screen.boundingBox()).toEqual({ x: 0, y: 16, width: 1280, height: 768 });
    expect(await screen.evaluate((canvas: HTMLCanvasElement) => [canvas.width, canvas.height])).toEqual([200, 120]);

    // a click goes to the machine; a key goes by what it writes: a capital is the capital,
    // whatever the machine's own layout is
    await screen.click({ position: await placeOn(screen, 50, 60) });
    await expect.poll(() => pixel(page, 55, 65)).toEqual([224, 64, 32]);
    await page.keyboard.press('a');
    await expect.poll(() => pixel(page, 5, 5)).toEqual([85, 158, 97]);
    await page.keyboard.press('Shift+A');
    await expect.poll(() => pixel(page, 5, 5)).toEqual([85, 190, 65]);

    // the wheel: a Mac scrolls by a pixel for a step of the wheel, so a turn of a hundred
    // pixels on the person's device is a hundred rows there, and no more
    const bar = (row: number) => pixel(page, 197, row);
    await page.mouse.move(100, 60);
    await screen.hover({ position: await placeOn(screen, 100, 60) });
    await page.mouse.wheel(0, 100);
    await expect.poll(() => bar(99)).toEqual([48, 208, 16]);
    expect(await bar(100)).not.toEqual([48, 208, 16]);
    // a trackpad's small turns add up, and a turn the other way takes them back
    for (const turn of [3, 3, 3, 1]) await page.mouse.wheel(0, turn);
    await expect.poll(() => bar(109)).toEqual([48, 208, 16]);
    expect(await bar(110)).not.toEqual([48, 208, 16]);
    await page.mouse.wheel(0, -60);
    await expect.poll(() => bar(50)).not.toEqual([48, 208, 16]);
    expect(await bar(49)).toEqual([48, 208, 16]);

    // the keys a browser keeps for itself are a Mac's own, in the menu of the session's bar
    await page.getByRole('button', { name: "open the session's bar" }).click();
    const sessionBar = page.getByRole('toolbar', { name: "the session's bar" });
    await sessionBar.getByRole('button', { name: 'keys' }).click();
    await expect(sessionBar.getByRole('menuitem')).toHaveText(['cmd + tab', 'cmd + space', 'cmd + w', 'cmd + q', 'cmd + opt + esc']);
    await accessible(page);
    await page.keyboard.press('Escape');
    await sessionBar.getByRole('button', { name: 'end' }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/mac-01`);

    // a desktop on Linux that asks for nothing opens with nothing asked, and scrolls by a step a notch
    await page.goto(`${AWAY_THAT_KEEPS}/machines/tux-02/desktop`);
    const tux = page.getByRole('application', { name: 'the desktop of tux-02' });
    await expect(tux).toBeVisible();
    await expect.poll(() => pixel(page, 10, 10)).toEqual([241, 242, 243]);
    await tux.hover({ position: await placeOn(tux, 100, 60) });
    await page.mouse.wheel(0, 100);
    await expect.poll(() => bar(0)).toEqual([48, 208, 16]);
    expect(await bar(1)).not.toEqual([48, 208, 16]);
    await page.getByRole('button', { name: "open the session's bar" }).click();
    await sessionBar.getByRole('button', { name: 'keys' }).click();
    await expect(sessionBar.getByRole('menuitem').first()).toHaveText('ctrl + alt + del');
    await page.keyboard.press('Escape');
    await sessionBar.getByRole('button', { name: 'end' }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/tux-02`);
    expect(seen.complaints).toEqual([]);
  });

  test.describe('with fingers a phone tells of itself', () => {
    test.use({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } });

    test("the pointer that fingers move takes the machine's shapes, and a tap and a pinch do what they do on a trackpad", async ({ page }) => {
      const seen = watch(page);
      const said: string[] = [];
      page.on('websocket', (socket) => socket.on('framesent', ({ payload }) => void (typeof payload === 'string' && said.push(payload))));
      await page.goto(`${AWAY_THAT_KEEPS}/machines/desk-01/desktop`);
      await page.getByLabel('Name').fill('CORP\\alex.urban');
      await page.getByLabel('Password').fill('a password that exists for these tests alone');
      await page.getByRole('button', { name: 'sign in' }).click();
      const screen = page.getByRole('application', { name: 'the desktop of desk-01' });
      await expect(screen).toBeVisible();
      await expect.poll(() => pixel(page, 10, 10)).not.toEqual([0, 0, 0]);
      // the desktop is asked for as a phone's, which has a computer's room
      expect(JSON.parse(said[0] ?? '{}')).toMatchObject({ width: 390, phone: true });
      // fingers as the phone's screen tells of them, not as events a page makes up: the
      // browser decides what is a pointer's, and what it would scroll or zoom itself
      const browser = await page.context().newCDPSession(page);
      const touch = (type: 'touchStart' | 'touchMove' | 'touchEnd', points: [number, number][]) =>
        browser.send('Input.dispatchTouchEvent', { type, touchPoints: points.map(([x, y], id) => ({ x, y, id })) });
      // each step goes further than a tap may move, so that however slowly the steps come
      // the finger is seen to move before it would rest
      const slide = async (from: [number, number], to: [number, number]) => {
        await touch('touchStart', [from]);
        const steps = Math.ceil(Math.hypot(to[0] - from[0], to[1] - from[1]) / 15);
        for (let step = 1; step <= steps; step++) {
          await touch('touchMove', [[from[0] + ((to[0] - from[0]) * step) / steps, from[1] + ((to[1] - from[1]) * step) / steps]]);
        }
        await touch('touchEnd', []);
      };
      const pointer = page.locator('.spointer');
      const at = async () => (await pointer.getAttribute('data-at'))!.split(',').map(Number) as [number, number];
      const own = pointer.locator('.sarrow');
      const machines = pointer.locator('.sshape');
      const wide = await screen.evaluate((canvas) => (canvas as HTMLCanvasElement).width);
      // the picture is drawn before the page lays it out: fingers count from then on
      await expect(pointer).toHaveAttribute('data-at', `${wide / 2},60`);

      // a finger carries the pointer, which is Away's arrow over what the machine draws as usual
      await slide([100, 700], [160, 700]);
      await expect(own).toBeVisible();
      await expect(machines).toBeHidden();
      const [x] = await at();
      expect(x).toBeGreaterThan(wide / 2);
      // over the edge of what the machine shows it takes the arrows the machine gives,
      // with their point where the pointer is
      for (let more = 0; more < 6 && (await at())[0] < wide - 1; more++) await slide([40, 700], [380, 700]);
      expect((await at())[0]).toBe(wide - 1);
      await expect(machines).toBeVisible();
      await expect(own).toBeHidden();
      expect(await machines.getAttribute('src')).toMatch(/^blob:/);
      const tip = (await pointer.boundingBox())!;
      const shape = (await machines.boundingBox())!;
      // the stand-in's arrows are 16 pixels with their point at 7, 8: never smaller than that
      expect(shape.width).toBeGreaterThanOrEqual(16);
      expect(Math.abs(shape.x + (7 * shape.width) / 16 - tip.x)).toBeLessThanOrEqual(1);
      expect(Math.abs(shape.y + (8 * shape.height) / 16 - tip.y)).toBeLessThanOrEqual(1);
      // back from the edge it is the usual arrow again
      await slide([300, 700], [200, 700]);
      await expect(own).toBeVisible();
      await expect(machines).toBeHidden();

      // a tap clicks where the pointer is, wherever the finger is; with the usual arrow
      // it brings no keyboard
      const [cx, cy] = await at();
      await Promise.all([touch('touchStart', [[200, 760]]), touch('touchEnd', [])]);
      await expect.poll(() => pixel(page, Math.min(cx + 5, wide - 1), cy + 5)).toEqual([224, 64, 32]);
      await expect(page.locator('.skeys')).toHaveCount(0);
      // a finger that came down right after the tap would hold the button, to drag
      await page.waitForTimeout(300);

      // two fingers that spread zoom into the picture, and the phone zooms nothing itself
      const before = (await screen.boundingBox())!;
      await touch('touchStart', [[150, 450], [200, 450]]);
      for (const to of [230, 260, 290, 320, 350]) await touch('touchMove', [[150, 450], [to, 450]]);
      await touch('touchEnd', []);
      await expect.poll(async () => (await screen.boundingBox())!.width).toBeGreaterThan(before.width * 2);
      expect(await page.evaluate(() => window.visualViewport?.scale ?? 1)).toBe(1);
      expect(seen.complaints).toEqual([]);
    });

    test("a tap where the machine's pointer is the bar over text brings the phone's keyboard, and above it the picture still shows to its top", async ({ page }) => {
      const seen = watch(page);
      await page.goto(`${AWAY_THAT_KEEPS}/machines/desk-01/desktop`);
      await page.getByLabel('Name').fill('CORP\\alex.urban');
      await page.getByLabel('Password').fill('a password that exists for these tests alone');
      await page.getByRole('button', { name: 'sign in' }).click();
      const screen = page.getByRole('application', { name: 'the desktop of desk-01' });
      await expect.poll(() => pixel(page, 10, 10)).not.toEqual([0, 0, 0]);
      const browser = await page.context().newCDPSession(page);
      const touch = (type: 'touchStart' | 'touchMove' | 'touchEnd', points: [number, number][]) =>
        browser.send('Input.dispatchTouchEvent', { type, touchPoints: points.map(([x, y], id) => ({ x, y, id })) });
      const slide = async (from: [number, number], to: [number, number]) => {
        await touch('touchStart', [from]);
        const steps = Math.ceil(Math.hypot(to[0] - from[0], to[1] - from[1]) / 15);
        for (let step = 1; step <= steps; step++) {
          await touch('touchMove', [[from[0] + ((to[0] - from[0]) * step) / steps, from[1] + ((to[1] - from[1]) * step) / steps]]);
        }
        await touch('touchEnd', []);
      };
      const pointer = page.locator('.spointer');
      const at = async () => (await pointer.getAttribute('data-at'))!.split(',').map(Number) as [number, number];
      const wide = await screen.evaluate((canvas) => (canvas as HTMLCanvasElement).width);
      await expect(pointer).toHaveAttribute('data-at', `${wide / 2},60`);

      // zoomed into, the picture is higher than what will show of it above the keyboard
      await touch('touchStart', [[150, 450], [200, 450]]);
      for (const to of [230, 260, 290, 320, 350]) await touch('touchMove', [[150, 450], [to, 450]]);
      await touch('touchEnd', []);
      await expect.poll(async () => (await screen.boundingBox())!.height).toBeGreaterThan(444);
      // over the stand-in's left edge its pointer is the bar a desktop has over text
      for (let more = 0; more < 8 && (await at())[0] > 0; more++) await slide([340, 700], [40, 700]);
      expect((await at())[0]).toBe(0);
      await expect(pointer.locator('.sshape')).toBeVisible();

      // the phone's keyboard, as a phone brings it: it covers the foot of the window, and
      // the phone moved what shows of the page down by a little
      await page.evaluate(() => {
        const shows = window.visualViewport!;
        Object.defineProperty(shows, 'height', { configurable: true, get: () => 444 });
        Object.defineProperty(shows, 'offsetTop', { configurable: true, get: () => 120 });
      });
      // a tap there clicks, and the phone's keyboard comes up with the row of the keys it
      // lacks. The finger comes up as soon as the browser takes it, however slowly the
      // test's touches arrive
      await Promise.all([touch('touchStart', [[200, 300]]), touch('touchEnd', [])]);
      await expect(page.locator('.styped')).toBeFocused();
      const row = page.getByRole('group', { name: 'the keys a phone lacks' });
      await expect(row).toBeVisible();
      await expect(page.locator('.sess')).toHaveClass(/\btyping\b/);
      await page.waitForTimeout(300);
      // the session has what shows of the page: the row at its foot, over the keyboard, and the picture above
      const keys = (await row.boundingBox())!;
      expect(Math.round(keys.y + keys.height)).toBe(564);
      const room = (await page.locator('.sess .holds').boundingBox())!;
      expect([Math.round(room.y), Math.round(room.height)]).toEqual([120, 395]);

      // a finger carries the pointer up, and what shows of the picture follows it to the
      // picture's top, which is in sight
      for (let more = 0; more < 8 && (await at())[1] > 0; more++) await slide([200, 480], [200, 140]);
      expect((await at())[1]).toBe(0);
      await expect.poll(async () => Math.round((await screen.boundingBox())!.y)).toBe(120);
      expect((await pointer.boundingBox())!.y).toBeGreaterThanOrEqual(120);
      await expect(page.locator('.styped')).toBeFocused();
      expect(seen.complaints).toEqual([]);
    });
  });

  test('on a phone a desktop is fitted to the screen, fingers move the pointer as on a trackpad, and two of them scroll and zoom', async ({ page }) => {
    const seen = watch(page);
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto(`${AWAY_THAT_KEEPS}/machines/mac-01/desktop`);
    await page.getByLabel('Password').fill('a desktop');
    await page.getByRole('button', { name: 'sign in' }).click();
    const screen = page.getByRole('application', { name: 'the desktop of mac-01' });
    await expect(screen).toBeVisible();
    await expect.poll(() => pixel(page, 10, 10)).toEqual([241, 242, 243]);
    // the whole of the machine's screen shows, as wide as the phone's
    expect(await screen.boundingBox()).toEqual({ x: 0, y: 305, width: 390, height: 234 });

    // the pointer that fingers move is Away's own arrow: it shows with the first finger,
    // in the middle of the machine's screen, and no tap has clicked anywhere yet
    const arrow = page.locator('.spointer');
    await expect(arrow).toBeHidden();
    const pointer = async () => (await arrow.getAttribute('data-at'))!.split(',').map(Number) as [number, number];
    const first = finger(screen, 1);
    const second = finger(screen, 2);

    // a finger that moves carries the pointer along, from where it was and not from
    // where the finger is: here to the right and down, beside the picture too
    await first.down(40, 700);
    await expect(arrow).toBeVisible();
    expect(await pointer()).toEqual([100, 60]);
    for (const [x, y] of [[52, 702], [80, 710], [110, 720]] as const) await first.move(x, y);
    await first.up(110, 720);
    const [x, y] = await pointer();
    expect(x).toBeGreaterThan(125);
    expect(x).toBeLessThan(200);
    expect(y).toBeGreaterThan(64);
    expect(y).toBeLessThan(120);
    // the arrow's tip is where the pointer is, in the picture as it lies on the phone
    const tip = await arrow.boundingBox();
    expect(Math.abs(tip!.x - (x * 390) / 200)).toBeLessThanOrEqual(1);
    expect(Math.abs(tip!.y - (305 + (y * 234) / 120))).toBeLessThanOrEqual(1);

    // a tap clicks where the pointer is, wherever the finger is
    expect(await pixel(page, Math.min(x + 5, 199), Math.min(y + 5, 119))).not.toEqual([224, 64, 32]);
    await first.down(300, 200);
    await first.up(300, 200);
    await expect.poll(() => pixel(page, Math.min(x + 5, 199), Math.min(y + 5, 119))).toEqual([224, 64, 32]);
    expect(await pointer()).toEqual([x, y]);

    // two fingers that go up together scroll down, as a page under a finger does: a
    // Mac scrolls by a row for a step, so the bar is about as long as the fingers went
    const bar = (row: number) => pixel(page, 197, row);
    await first.down(150, 600);
    await second.down(220, 600);
    for (let up = 10; up <= 60; up += 10) {
      await first.move(150, 600 - up);
      await second.move(220, 600 - up);
    }
    await first.up(150, 540);
    await second.up(220, 540);
    await expect.poll(() => bar(35)).toEqual([48, 208, 16]);
    expect(await bar(60)).not.toEqual([48, 208, 16]);
    // and the pointer stayed where it was
    expect(await pointer()).toEqual([x, y]);

    // two fingers that spread zoom into the picture, and the pointer comes along into the
    // part that shows, which follows it from then on; two that close bring the whole back
    await first.down(150, 420);
    await second.down(200, 420);
    for (const to of [230, 260, 290, 320, 350]) await second.move(to, 420);
    await first.up(150, 420);
    await second.up(350, 420);
    const zoomed = await screen.boundingBox();
    expect(zoomed!.width).toBeGreaterThan(800);
    expect(zoomed!.width / zoomed!.height).toBeCloseTo(200 / 120, 2);
    const came = await arrow.boundingBox();
    expect(came!.x).toBeGreaterThanOrEqual(60);
    expect(came!.x).toBeLessThanOrEqual(330);
    await first.down(60, 500);
    for (const to of [75, 110, 150]) await first.move(to, 500);
    await first.up(150, 500);
    const shown = await arrow.boundingBox();
    expect(shown!.x).toBeGreaterThanOrEqual(0);
    expect(shown!.x).toBeLessThanOrEqual(390);
    await first.down(100, 420);
    await second.down(300, 420);
    for (const to of [270, 240, 210, 180, 150, 120]) await second.move(to, 420);
    await first.up(100, 420);
    await second.up(120, 420);
    await expect.poll(() => screen.boundingBox()).toEqual({ x: 0, y: 305, width: 390, height: 234 });

    // a mouse has the browser's own pointer: Away's arrow goes
    await page.mouse.move(200, 400);
    await expect(arrow).toBeHidden();
    await page.getByRole('button', { name: "open the session's bar" }).click();
    await accessible(page);
    await page.getByRole('toolbar', { name: "the session's bar" }).getByRole('button', { name: 'end' }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/mac-01`);
    expect(seen.complaints).toEqual([]);
  });

  test("on a phone the bar brings the phone's keyboard with the keys it lacks, and what is typed goes to the machine", async ({ page }) => {
    const seen = watch(page);
    await page.setViewportSize({ width: 390, height: 844 });
    const names = (row: Locator) => row.getByRole('button').evaluateAll((keys) => keys.map((key) => key.getAttribute('aria-label') ?? key.textContent));
    const row = page.getByRole('group', { name: 'the keys a phone lacks' });
    const bar = page.getByRole('toolbar', { name: "the session's bar" });
    const keyboard = async () => {
      await page.getByRole('button', { name: "open the session's bar" }).click();
      await bar.getByRole('button', { name: 'keyboard' }).click();
    };

    // a Mac's desktop, which is told of keys by what they write
    await page.goto(`${AWAY_THAT_KEEPS}/machines/mac-01/desktop`);
    await page.getByLabel('Password').fill('a desktop');
    await page.getByRole('button', { name: 'sign in' }).click();
    const screen = page.getByRole('application', { name: 'the desktop of mac-01' });
    await expect.poll(() => pixel(page, 10, 10)).toEqual([241, 242, 243]);
    // the row is not there before the keyboard is asked for; then the field the phone
    // types into has the focus, and the row lies at the foot with a Mac's own keys
    await expect(row).toHaveCount(0);
    await keyboard();
    const field = page.getByLabel('what is typed here goes to mac-01');
    await expect(field).toBeFocused();
    expect(await names(row)).toEqual(['esc', 'tab', 'ctrl', 'opt', 'cmd', 'left', 'up', 'down', 'right', 'fn']);
    const key = await row.getByRole('button', { name: 'esc' }).boundingBox();
    expect([key!.height, key!.y + key!.height]).toEqual([48, 844]);
    // the picture has the room above the row
    await expect.poll(() => screen.boundingBox()).toEqual({ x: 0, y: 280.5, width: 390, height: 234 });
    await accessible(page);

    // what is typed goes to the machine as what it writes
    await page.keyboard.type('a');
    await expect.poll(() => pixel(page, 5, 5)).toEqual([85, 158, 97]);
    await page.keyboard.type('A');
    await expect.poll(() => pixel(page, 5, 5)).toEqual([85, 190, 65]);
    // ctrl is held for the next key and let go after it: with it a letter is the key
    // itself, which this machine takes for copying and leaves no mark for
    const ctrl = row.getByRole('button', { name: 'ctrl' });
    await ctrl.click();
    await expect(ctrl).toHaveAttribute('aria-pressed', 'true');
    await expect(field).toBeFocused();
    await page.keyboard.type('c');
    await expect(ctrl).toHaveAttribute('aria-pressed', 'false');
    await page.keyboard.type('d');
    await expect.poll(() => pixel(page, 5, 5)).toEqual([85, 155, 100]);
    // a second tap lets a held key go at once
    await ctrl.click();
    await ctrl.click();
    await expect(ctrl).toHaveAttribute('aria-pressed', 'false');
    await page.keyboard.type('c');
    await expect.poll(() => pixel(page, 5, 5)).toEqual([85, 156, 99]);

    // fn brings the further row, and brings the first one back
    await row.getByRole('button', { name: 'fn' }).click();
    expect(await names(row)).toEqual(['f1', 'f2', 'f3', 'f4', 'f5', 'f6', 'f7', 'f8', 'f9', 'f10', 'f11', 'f12', 'home', 'end', 'pg up', 'pg dn', 'fn']);
    await row.getByRole('button', { name: 'f5' }).click();
    await row.getByRole('button', { name: 'fn' }).click();
    expect((await names(row)).slice(0, 2)).toEqual(['esc', 'tab']);
    await expect(field).toBeFocused();

    // a tap on the picture clicks where the pointer is, and the keyboard stays
    const one = finger(screen, 1);
    await one.down(200, 400);
    await one.up(200, 400);
    await expect.poll(() => pixel(page, 105, 65)).toEqual([224, 64, 32]);
    await expect(field).toBeFocused();
    await expect(row).toBeVisible();
    // the bar takes the keys from the field: the keyboard goes, and the picture has
    // the whole screen again
    await page.getByRole('button', { name: "open the session's bar" }).click();
    await expect(row).toHaveCount(0);
    await expect(bar.getByRole('button', { name: 'keyboard' })).toHaveAttribute('aria-pressed', 'false');
    await expect.poll(() => screen.boundingBox()).toEqual({ x: 0, y: 305, width: 390, height: 234 });
    await bar.getByRole('button', { name: 'end' }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/mac-01`);

    // a Windows desktop is told the character itself, whatever its own layout is, and
    // the keys of the row by their places; with ctrl a letter is its key
    await page.goto(`${AWAY_THAT_KEEPS}/machines/desk-01/desktop`);
    await page.getByLabel('Name').fill('CORP\\alex.urban');
    await page.getByLabel('Password').fill('a password that exists for these tests alone');
    await page.getByRole('button', { name: 'sign in' }).click();
    await expect(page.getByRole('application', { name: 'the desktop of desk-01' })).toBeVisible();
    await keyboard();
    await expect(page.getByLabel('what is typed here goes to desk-01')).toBeFocused();
    expect(await names(row)).toEqual(['esc', 'tab', 'ctrl', 'alt', 'left', 'up', 'down', 'right', 'fn']);
    await page.keyboard.type('a');
    await expect.poll(() => pixel(page, 5, 5)).toEqual([85, 158, 97]);
    await page.keyboard.type('é');
    await expect.poll(() => pixel(page, 5, 5)).toEqual([85, 22, 233]);
    await row.getByRole('button', { name: 'esc' }).click();
    await expect.poll(() => pixel(page, 5, 5)).toEqual([85, 254, 1]);
    await row.getByRole('button', { name: 'ctrl' }).click();
    await page.keyboard.type('c');
    await expect.poll(() => pixel(page, 5, 5)).toEqual([85, 209, 46]);
    await page.keyboard.press('Backspace');
    await expect.poll(() => pixel(page, 5, 5)).toEqual([85, 241, 14]);
    await page.getByRole('button', { name: "open the session's bar" }).click();
    await bar.getByRole('button', { name: 'end' }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/desk-01`);
    expect(seen.complaints).toEqual([]);
  });

  test("on a phone a program's rail waits at the left edge, and is swiped in over the picture", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto(`${AWAY_THAT_KEEPS}/machines/apps-01/programs/Books`);
    await page.getByLabel('Name').fill('CORP\\alex.urban');
    await page.getByLabel('Password').fill('a password that exists for these tests alone');
    await page.getByRole('button', { name: 'sign in' }).click();
    const screen = page.getByRole('application', { name: 'the windows of Books' });
    await expect(screen).toBeVisible();
    // the picture has the whole width, and the rail is not there: only the strip at the edge
    const bar = page.getByRole('toolbar', { name: "the session's bar" });
    await expect(bar).toHaveCount(0);
    const edge = page.getByRole('button', { name: "open the session's bar" });
    await expect(edge).toBeVisible();
    // nothing takes width from it: it sits in the middle of the whole width
    const box = await screen.boundingBox();
    expect(Math.abs(box!.x + box!.width / 2 - 195)).toBeLessThanOrEqual(2);
    // a swipe from the edge brings the rail in, with the mark, the window, the controls and the clock
    const at = await edge.boundingBox();
    await page.mouse.move(at!.x + 4, at!.y + at!.height / 2);
    await page.mouse.down();
    await page.mouse.move(at!.x + 140, at!.y + at!.height / 2, { steps: 8 });
    await page.mouse.up();
    await expect(bar).toBeVisible();
    await expect(bar.getByRole('button', { name: 'open a program' })).toBeFocused();
    await expect(bar.getByRole('list', { name: 'windows' }).getByRole('listitem')).toHaveCount(1);
    await expect(bar.getByLabel('the time on your device')).toBeVisible();
    await accessible(page);
    // a touch beside it puts it away again, and so does Esc after a tap on the edge
    await page.mouse.click(300, 400);
    await expect(bar).toHaveCount(0);
    await expect(edge).toBeVisible();
    await edge.click();
    await expect(bar).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(bar).toHaveCount(0);
    await edge.click();
    await bar.getByRole('button', { name: 'end' }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/apps-01`, { timeout: 15000 });
  });

  test('a machine that is not there fails at its step and says why, and what Away does not open yet says so', async ({ page }) => {
    await page.goto(`${AWAY_THAT_KEEPS}/machines/gone-02/desktop`);
    const steps = page.getByRole('list', { name: 'the steps to gone-02' }).getByRole('listitem');
    await expect(page.getByRole('alert')).toHaveText('It refused the connection. Remote access may be switched off there.');
    await expect(steps.nth(0)).toContainText('Reaching gone-02');
    await expect(page.getByText('Questions go to it-help@example.com.')).toBeVisible();
    // the technical reason, for whoever is asked for help
    await page.getByText('details', { exact: true }).click();
    await expect(page.locator('.dtl p')).toContainText('refused the connection');
    await accessible(page);
    // trying again tries again, and the machines are a click away
    await page.getByRole('button', { name: 'try again' }).click();
    await expect(page.getByRole('alert')).toHaveText('It refused the connection. Remote access may be switched off there.');
    await page.getByRole('button', { name: 'machines' }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines/gone-02`);

    // a shell, which this version doesn't open
    await page.goto(`${AWAY_THAT_KEEPS}/machines/build-01/desktop`);
    await expect(page.getByRole('heading', { name: "build-01 can't be opened yet" })).toBeVisible();
    await expect(page.getByText('This version of Away opens desktops and the programs of Windows machines, and nothing else yet.')).toBeVisible();
    await expect(page.getByRole('button', { name: 'try again' })).toHaveCount(0);
    await accessible(page);
    // and a machine no rule gives is not there
    await page.goto(`${AWAY_THAT_KEEPS}/machines/nowhere/desktop`);
    await expect(page.getByRole('heading', { name: 'no machine of that name for you' })).toBeVisible();
    await page.getByRole('button', { name: 'machines' }).click();
    await expect(page).toHaveURL(`${AWAY_THAT_KEEPS}/machines`);
  });
});

test('without a database no machine is opened, and the page says why', async ({ page }) => {
  await page.goto('/machines/fin-app-02');
  // a machine that offers more than its desktop is opened from its page
  await page.getByRole('link', { name: 'Windows desktop' }).click();
  await expect(page).toHaveURL(`${AWAY}/machines/fin-app-02/desktop`);
  await expect(page.getByRole('heading', { name: "away can't open machines right now" })).toBeVisible();
  await expect(page.getByText("No machine is opened without a record, and Away can't write its records right now.")).toBeVisible();
  await accessible(page);
});

test("the session's messages are written and read as the examples say that the gateway is tried against too", async () => {
  const {
    begins,
    copied,
    copiedLong,
    copiedPicture,
    credentials,
    did,
    file,
    gives,
    givesNothing,
    leaves,
    ofTheirFile,
    readCopiedPicture,
    readIcon,
    readPointer,
    readPieceOfAFile,
    readRectangle,
    readSaid,
    readTrayPicture,
    seen,
    sized,
    start,
    trayDoes,
    windowDoes,
  } = await import(
    '../src/session/wire'
  );
  const examples = JSON.parse(readFileSync('../crates/away-wire/fixtures/messages.json', 'utf8')) as Record<string, { text?: string; bytes?: string }[]>;
  const hex = (bytes: Uint8Array) => Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');
  const bytes = (written: string) => new Uint8Array((written.match(/../g) ?? []).map((pair) => parseInt(pair, 16)));

  // what the gateway says
  const said = (examples.to_browser ?? []).map((example) =>
    example.text
      ? readSaid(example.text)
      : (readRectangle(bytes(example.bytes!).buffer) ??
        readIcon(bytes(example.bytes!).buffer) ??
        readTrayPicture(bytes(example.bytes!).buffer) ??
        readCopiedPicture(bytes(example.bytes!).buffer) ??
        readPieceOfAFile(bytes(example.bytes!).buffer) ??
        readPointer(bytes(example.bytes!).buffer)),
  );
  expect(said.slice(0, 5)).toEqual([{ step: 'reaching' }, { step: 'first-picture' }, { asks: { again: false } }, { asks: { again: true } }, { desktop: { width: 1280, height: 800 } }]);
  expect(said[5]).toEqual({ left: 64, top: 128, width: 200, height: 120, codec: 'PNG', data: new Uint8Array([0x89, 0x50, 0x4e, 0x47]) });
  expect(said.slice(6, 9)).toEqual([{ drawn: 7 }, { failed: { step: 'reaching', why: 'no-answer', details: 'no answer within 10 seconds' } }, { ended: 'left' }]);
  expect(said.slice(9)).toEqual([
    { windows: [{ id: 65537, title: 'Ledger', shown: 'as-it-is', listed: true, seen: [[20, 10, 180, 110]] }], in_front: 65537 },
    { asks: { again: false, instead: true } },
    { clipboard: { to: true, from: false } },
    { copied: 'two\nlines' },
    { window: 65537, png: new Uint8Array([0x89, 0x50, 0x4e, 0x47]) },
    { started: { program: 'Wages', ok: false, details: 'the machine does not find the program (its own code 0x00000003)' } },
    { tray: [{ window: 65537, icon: 1, tip: 'Ledger – 2 reminders' }] },
    { window: 65537, icon: 1, png: new Uint8Array([0x89, 0x50, 0x4e, 0x47]) },
    { asks: { again: true, only: 'password' } },
    { desktop: { width: 3024, height: 1964, keys: 'written' } },
    new Uint8Array([0x89, 0x50, 0x4e, 0x47]),
    { clipboard: { to: true, from: true, pictures: true } },
    { files: [{ name: 'notes.txt', size: 11 }, { name: 'folder', folder: true }, { name: 'folder/data.bin', size: 5_000_000_000 }] },
    new Uint8Array([0x68, 0x65, 0x6c, 0x6c, 0x6f]),
    { file: 'whole' },
    { file: 'failed' },
    { wants: { file: 1, from: 5_000_000_000, length: 100_000 } },
    { formatted: '<b>two</b>\nlines' },
    { x: 7, y: 8, png: new Uint8Array([0x89, 0x50, 0x4e, 0x47]) },
    { pointer: 'usual' },
    { pointer: 'none' },
    { windows: [], in_front: null, whole: true },
  ]);
  expect([
    readSaid('no JSON'),
    readSaid('7'),
    readRectangle(new Uint8Array([2, 0, 0, 0, 0, 0, 0, 0, 0, 1]).buffer),
    readIcon(new Uint8Array([1, 0, 0, 0, 0, 0, 0, 0, 0, 1]).buffer),
    readIcon(new Uint8Array([2, 0, 1]).buffer),
    readTrayPicture(new Uint8Array([2, 0, 1, 0, 1, 0, 0, 0, 1, 0x89]).buffer),
    readCopiedPicture(new Uint8Array([1, 0x89, 0x50]).buffer),
    readCopiedPicture(new Uint8Array([4]).buffer),
    readPointer(new Uint8Array([6, 0, 7, 0, 8]).buffer),
    readPointer(new Uint8Array([1, 0, 7, 0, 8, 0x89]).buffer),
  ]).toEqual([null, null, null, null, null, null, null, null, null, null]);

  // what the pages say
  const written = [
    begins('7f3a', 1280, 800, 2055, 200),
    credentials('CORP\\alex.urban', 'a "password"'),
    seen(7),
    leaves(),
    hex(did([{ moved: { x: 640, y: 400 } }])),
    hex(
      did([
        { button: { button: 0, down: true, x: 640, y: 400 } },
        { button: { button: 2, down: false, x: 1, y: 2 } },
        { wheel: { by: -120, sideways: false, x: 3, y: 4 } },
        { wheel: { by: 120, sideways: true, x: 3, y: 4 } },
        { key: { code: 0x1e, extended: false, down: true } },
        { key: { code: 0x4d, extended: true, down: false } },
        { character: { unit: 0x20ac, down: true } },
        { locks: { scroll: false, num: true, caps: true } },
      ]),
    ),
    windowDoes(65537, 'close'),
    sized(1440, 900, 200),
    ...copied('a text\nof two lines'),
    start('Wages'),
    trayDoes(65537, 1, 'menu'),
    hex(
      did([
        { written: { sym: 0xffeb, down: true } },
        { written: { sym: 0x010020ac, down: false } },
      ]),
    ),
    ...copiedPicture(new Uint8Array([0x89, 0x50, 0x4e, 0x47])).map(hex),
    file(2),
    file('none'),
    gives([
      { name: 'report.txt', size: 8 },
      { name: 'data.bin', size: 5_000_000_000 },
    ]),
    ...ofTheirFile(new TextEncoder().encode('hello')).map(hex),
    givesNothing(),
    ...copied('bold', '<b>bold</b>'),
    ...copiedLong('{"copied":"long"}').map(hex),
    begins('7f3a', 412, 763, 1033, 263, true),
    sized(891, 356, 263, true),
  ];
  // text that is longer than a message goes as the message that says it, in pieces
  const long = copied('x'.repeat(100_000));
  expect(long.map((piece) => (typeof piece === 'string' ? piece : [piece[0], piece[1], piece.byteLength]))).toEqual([
    [0x12, 1, 49_154],
    [0x12, 0, 49_154],
    [0x12, 2, 1_711],
  ]);
  // a picture that is longer than a message goes in pieces: the first, those between, the last
  const pieces = copiedPicture(new Uint8Array(100_000).fill(7));
  expect(pieces.map((piece) => [piece[0], piece[1], piece.byteLength])).toEqual([
    [0x10, 1, 49_154],
    [0x10, 0, 49_154],
    [0x10, 2, 1_698],
  ]);
  expect(written).toEqual((examples.from_browser ?? []).map((example) => example.text ?? example.bytes));
});

test('without a database nothing can be starred, and the pages show no stars', async ({ page }) => {
  await page.goto('/programs');
  await expect(page.locator('section.grp h2')).toHaveText(['programs 4']);
  await expect(page.getByRole('button', { name: /favourites/ })).toHaveCount(0);
  await page.goto('/machines/fin-app-02');
  await expect(page.getByRole('heading', { name: 'fin-app-02' })).toBeVisible();
  await expect(page.getByRole('button', { name: /favourites/ })).toHaveCount(0);
});
