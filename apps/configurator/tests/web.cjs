// Run after cargo web build with playwright-core and Chrome installed.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('playwright-core');

const root = path.resolve(__dirname, '../../../target/web');
const origin = 'http://localhost';

async function catalogue(browser, name, images, corrupt) {
  const page = await browser.newPage({ locale: 'en-AU', viewport: { width: 1360, height: 900 } });
  page.setDefaultTimeout(20000);
  const requests = [];
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.route('**/*', async route => {
    const url = new URL(route.request().url());
    if (url.origin !== origin) return route.abort();
    const file = path.join(root, url.pathname === '/' ? '/index.html' : url.pathname);
    if (url.pathname.endsWith('.bin') || url.pathname.endsWith('.uf2')) {
      const image = path.basename(file);
      if (!requests.length) {
        await page.getByText('Loading and verifying firmware…', { exact: true }).waitFor();
      }
      requests.push(image);
      if (image === corrupt) {
        const body = fs.readFileSync(file);
        body[1200] ^= 1;
        return route.fulfill({ body });
      }
    }
    return route.fulfill({ path: file });
  });
  const button = label => page.getByRole('button', { name: label, exact: true });
  await page.goto(origin);
  await button('Install firmware').click({ force: true });
  const dygma = name.startsWith('Dygma ');
  const brand = button(dygma ? '2 models Dygma' : '2 models ZSA');
  await brand.waitFor();
  assert.equal(await button('Select ' + name).count(), 0);
  await brand.click({ force: true });
  await button('Select ' + name).waitFor();
  assert.equal(await button('Select Dygma Defy Wired').count(), Number(dygma));
  assert.equal(await button('Select Dygma Defy Wireless').count(), Number(dygma));
  for (const label of ['Select ' + name, 'Get latest firmware']) {
    await button(label).click({ force: true });
  }
  const wired = name === 'Dygma Defy Wired';
  const start = button(wired ? 'Save Neuron UF2' : name === 'Dygma Defy Wireless' ? 'Start installation' : 'Check keyboard');
  if (corrupt) {
    await page.getByText(/failed verification/).first().waitFor();
    assert.equal(await start.count(), 0);
  } else {
    await start.waitFor();
    const risk = page.getByRole('checkbox', { name: 'I accept the risks of flashing firmware' });
    if (dygma) {
      assert.ok(await start.isDisabled());
      assert.equal(await page.getByRole('link', { name: 'Read the disclaimer' }).getAttribute('href'),
        'https://github.com/mbwilding/KeyHoarder/blob/main/DISCLAIMER.md');
      await risk.click({ force: true });
      await start.and(page.getByRole('button', { disabled: false })).waitFor();
    } else {
      assert.equal(await risk.count(), 0);
    }
    assert.ok(await start.isEnabled());
    if (wired) {
      assert.equal(await button('Install both halves').count(), 0);
      assert.equal(await button('Start installation').count(), 0);
      await page.getByText('Experimental', {exact: true}).first().waitFor();
      await page.evaluate(() => {
        window.showSaveFilePicker = async ({ suggestedName }) => ({
          name: suggestedName,
          async createWritable() {
            return {
              async write(bytes) {
                const hash = await crypto.subtle.digest('SHA-256', bytes);
                window.saved = [suggestedName, Array.from(new Uint8Array(hash))];
              },
              async close() {},
            };
          },
        });
      });
      await start.click({ force: true });
      const halves = button('Install both halves');
      await halves.waitFor();
      assert.ok(await halves.isEnabled());
      await risk.click({ force: true });
      await halves.and(page.getByRole('button', { disabled: true })).waitFor();
      assert.ok(await halves.isDisabled());
      const digest = require('node:crypto').createHash('sha256')
        .update(fs.readFileSync(path.join(root, 'firmware', images[0]))).digest();
      assert.deepEqual(await page.evaluate(() => window.saved), [images[0], [...digest]]);
    }
  }
  assert.deepEqual(requests, corrupt ? images.slice(0, images.indexOf(corrupt) + 1) : images);
  assert.deepEqual(errors, []);
  await page.close();
}

async function test(browser, hid) {
  const page = await browser.newPage({
    locale: 'en-AU',
    viewport: { width: 1360, height: 900 },
    userAgent: 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/140.0.0.0 Safari/537.36',
  });
  page.setDefaultTimeout(20000);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.route('**/*', route => {
    const url = new URL(route.request().url());
    if (url.origin !== origin) return route.abort();
    const file = url.pathname === '/' ? '/index.html' : url.pathname;
    return route.fulfill({ path: path.join(root, file) });
  });
  await page.addInitScript(enabled => {
    Object.defineProperty(navigator, 'gpu', { value: undefined });
    window.requests = [];
    window.reports = [];
    window.HIDDevice = class {
      productName = 'Virtual HID';
      constructor(vendorId, productId, reportId = 0) {
        this.vendorId = vendorId;
        this.productId = productId;
        const reports = [{ reportId }];
        this.collections = [{ usagePage: 0xff60, usage: 0x61, inputReports: reports, outputReports: reports }];
      }
      async open() { this.opened = true; this.wasOpened = true; }
      async close() { this.opened = false; }
      async sendReport(id, bytes) {
        window.reports.push([id, bytes.length]);
        throw new Error('Simulated lost report');
      }
    };
    window.unknown = new HIDDevice(0x1234, 0x9876);
    Object.defineProperty(navigator, 'usb', {
      value: {
        async getDevices() { window.requests.push('WebUSB'); return []; },
        async requestDevice() { window.requests.push('WebUSB'); },
      },
    });
    Object.defineProperty(navigator, 'hid', {
      value: enabled ? {
        async getDevices() { window.requests.push('WebHID'); return [window.unknown]; },
        async requestDevice(options) { window.requests.push(options.filters); return [window.unknown]; },
      } : undefined,
    });
  }, hid);
  const button = name => page.getByRole('button', { name, exact: true });
  const home = page.getByRole('button', { name: 'Home', description: 'KeyHoarder home', exact: true });
  // Rune mirrors controls for accessibility. The canvas handles pointer events.
  const click = locator => locator.click({ force: true });
  await page.goto(origin);
  await button('Try a virtual Defy Wireless').waitFor();
  assert.equal(await button('Connect USB').count(), Number(hid));
  if (hid) {
    await page.waitForFunction(() => window.requests.includes("WebHID"));
    await click(button('Connect USB'));
    await page.getByText('Choose a supported keyboard running KeyHoarder.').first().waitFor();
    assert.equal(await page.evaluate(() => !!window.unknown.wasOpened), false);
    assert.deepEqual(await page.evaluate(() => window.requests),
      ['WebHID', [{ usagePage: 0xff60, usage: 0x61 }]]);
  } else {
    assert.deepEqual(await page.evaluate(() => window.requests), []);
  }
  assert.equal(await page.getByRole('link', { name: 'Quick start' }).count(), 0);
  assert.equal(await page.getByRole('link', { name: 'Discord' }).getAttribute('href'), 'https://discord.gg/Eu6tPhn8TH');
  assert.equal(await page.getByRole('link', { name: 'GitHub' }).getAttribute('href'), 'https://github.com/mbwilding/KeyHoarder');
  const manifestPath = path.join(root, 'firmware', 'manifest.json');
  const desktop = fs.existsSync(manifestPath) && JSON.parse(fs.readFileSync(manifestPath)).desktop;
  const releases = 'https://github.com/mbwilding/KeyHoarder/releases';
  const href = desktop
    ? `${releases}/download/v${desktop}/KeyHoarder-${desktop}-linux-x86_64.AppImage`
    : releases;
  const details = desktop
    ? `Download the KeyHoarder desktop app for Linux (${desktop}, .AppImage)`
    : 'Choose a desktop version of KeyHoarder on GitHub.';
  const desktopLink = page.getByRole('link', { name: 'Desktop', exact: true });
  assert.equal(await desktopLink.getAttribute('href'), href);
  assert.equal(await desktopLink.getAttribute('aria-description'), details);
  await click(button('Try a virtual Defy Wireless'));
  await click(button('Key 17'));
  await click(page.getByRole('tab', { name: 'Media & LED' }));
  await button('Overlay').waitFor();
  if (desktop) {
    const download = page.getByRole('link', { name: 'Download', exact: true });
    assert.equal(await download.getAttribute('href'), href);
    assert.equal(await download.getAttribute('aria-description'), details);
    const link = await download.boundingBox();
    assert.ok(link.y + link.height <= page.viewportSize().height);
  }
  await click(page.getByRole('tab', { name: 'Keys & Shortcuts' }));
  await click(button('A'));
  await page.getByRole('button', { name: 'Save changes', disabled: false }).waitFor();
  await click(home);
  await page.getByText('Unsaved changes').waitFor();
  await page.getByText('86%', { exact: true }).waitFor();
  await click(button('Edit'));
  assert.ok(await button('Discard changes').isEnabled());
  await click(button('Discard changes'));
  await page.getByRole('button', { name: 'Save changes', disabled: true }).waitFor();
  await click(home);
  await button('Edit').waitFor();
  assert.equal(await page.getByText('Unsaved changes').count(), 0);
  if (hid) {
    await click(button('Remove'));
    await button('Try a virtual Defy Wireless').waitFor();
    await page.evaluate(() => {
      window.wired = new HIDDevice(0x35ef, 0x10);
      const devices = [window.unknown, window.wired, new HIDDevice(0x35ef, 0x12), new HIDDevice(0, 0, 5)];
      navigator.hid.getDevices = async () => devices;
      navigator.hid.onconnect();
    });
    await page.waitForFunction(() => window.reports.length >= 6);
    assert.equal(await page.evaluate(() => window.wired.wasOpened), true);
    assert.equal(await page.evaluate(() => !!window.unknown.wasOpened), false);
    assert.deepEqual(await page.evaluate(() => window.reports.sort()),
      [[0, 64], [0, 64], [0, 64], [0, 64], [5, 20], [5, 20]]);
  } else {
    const option = name => page.getByRole('option', { name, exact: true });
    await click(button('Language'));
    await click(option('Deutsch (DE)'));
    await button('Sprache').waitFor();
    assert.equal(await page.locator('html').getAttribute('lang'), 'de');
    assert.match(await desktopLink.getAttribute('aria-description'), desktop ? /herunterladen/ : /Wähle/);
    await page.reload();
    await click(button('Sprache'));
    await click(option('Automatisch'));
    await button('Language').waitFor();
    assert.equal(await page.locator('html').getAttribute('lang'), 'en');
    await page.route('**/app_bg.wasm', route => route.abort());
    await page.reload();
    await page.locator('#help').waitFor();
    assert.match(await page.locator('#loading [role=status]').innerText(), /could not start/);
  }
  assert.deepEqual(errors, []);
  await page.close();
}

(async () => {
  const browser = await chromium.launch(process.env.CHROME_BIN
    ? { executablePath: process.env.CHROME_BIN }
    : { channel: 'chrome' });
  try {
    for (const hid of [true, false]) {
      await test(browser, hid);
      console.log('Virtual Defy passed', hid ? 'with WebHID' : 'without WebHID');
    }
    if (process.env.KEYHOARDER_WEB_FIRMWARE) {
      const boards = {
        'Dygma Defy Wired': ['dygma-defy-wired-neuron.uf2', 'dygma-defy-wired-halves.bin'],
        'Dygma Defy Wireless': ['dygma-defy-neuron-wireless.bin', 'dygma-defy-neuron-wireless-keyscanner.bin'],
        'ZSA Moonlander': ['zsa-moonlander.bin'],
        'ZSA Voyager': ['zsa-voyager.bin'],
      };
      for (const [name, images] of Object.entries(boards)) {
        await catalogue(browser, name, images);
        for (const image of images) await catalogue(browser, name, images, image);
        console.log('Checked matching and damaged firmware for', name);
      }
    }
  } finally {
    await browser.close();
  }
})().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
