// The isolated web process must have its own seccomp filter in addition to
// the container's. A successful browser launch alone does not prove this.
import { readFileSync, readdirSync } from 'node:fs';
import { firefox } from 'playwright-core';

function filters(path) {
  const status = readFileSync('/proc/' + path + '/status', 'utf8');
  const count = Number(/^Seccomp_filters:\s*(\d+)$/m.exec(status)?.[1]);
  return { status, count };
}

export function sandboxed() {
  const parent = filters('self');
  if (!Number.isInteger(parent.count) || parent.count < 1) return false;
  return readdirSync('/proc').some(pid => {
    if (!/^\d+$/.test(pid)) return false;
    try {
      const { status, count } = filters(pid);
      return /^Name:\s*Isolated Web /m.test(status) && /^Seccomp:\s*2$/m.test(status)
        && /^NoNewPrivs:\s*1$/m.test(status) && /^CapEff:\s*0+$/m.test(status)
        && count > parent.count;
    } catch { return false; }
  });
}

export async function openFirefox() {
  const browser = await firefox.launch({
    headless: true,
    proxy: { server: 'http://127.0.0.1:1' },
    firefoxUserPrefs: {
      'network.proxy.allow_hijacking_localhost': true,
      'network.dns.disablePrefetch': true,
      'media.peerconnection.enabled': false,
      'fission.webContentIsolationStrategy': 1,
      'dom.file.createInChild': false,
      'dom.filesystem.pathcheck.disabled': false
    }
  });
  try {
    const page = await browser.newPage({ serviceWorkers: 'block' });
    await page.route('**/*', route => route.fulfill({ contentType: 'text/html', body: '<canvas></canvas>' }));
    await page.goto('https://sandbox.invalid/', { timeout: 5000 });
    if (!sandboxed()) throw Error('The Firefox content sandbox is unavailable.');
    await page.close();
    return browser;
  } catch (error) {
    await browser.close();
    throw error;
  }
}
