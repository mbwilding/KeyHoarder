// Run after cargo web build with playwright-core and Chrome installed.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('playwright-core');

const root = path.resolve(__dirname, '../../../target/web');
const origin = 'http://localhost';

async function catalogue(browser, name, images, corrupt) {
  const page = await browser.newPage({ viewport: { width: 1360, height: 900 } });
  page.setDefaultTimeout(20000);
  const requests = [];
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.route('**/*', route => {
    const url = new URL(route.request().url());
    if (url.origin !== origin) return route.abort();
    const file = path.join(root, url.pathname === '/' ? '/index.html' : url.pathname);
    if (url.pathname.endsWith('.bin')) {
      const image = path.basename(file);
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
  for (const label of ['Install firmware', 'Select ' + name, 'Get latest firmware']) {
    await button(label).click({ force: true });
  }
  const start = button(name === 'Dygma Defy' ? 'Start installation' : 'Check keyboard');
  if (corrupt) {
    await page.getByText(/failed verification/).first().waitFor();
    assert.equal(await start.count(), 0);
  } else {
    await start.waitFor();
    assert.ok(await start.isEnabled());
  }
  assert.deepEqual(requests, corrupt ? images.slice(0, images.indexOf(corrupt) + 1) : images);
  assert.deepEqual(errors, []);
  await page.close();
}

async function test(browser, hid) {
  const page = await browser.newPage({ viewport: { width: 1360, height: 900 } });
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
  await button('Try a virtual Defy').waitFor();
  assert.equal(await button('Connect USB').count(), Number(hid));
  if (hid) {
    await click(button('Connect USB'));
    await page.getByText('Choose a supported keyboard running KeyHoarder.').first().waitFor();
    assert.equal(await page.evaluate(() => !!window.unknown.wasOpened), false);
    assert.deepEqual(await page.evaluate(() => window.requests),
      ['WebHID', [{ usagePage: 0xff60, usage: 0x61 }]]);
  } else {
    assert.deepEqual(await page.evaluate(() => window.requests), []);
  }
  assert.match(await page.getByRole('link', { name: 'Quick start' }).getAttribute('href'), /quick-start\.md$/);
  await click(button('Try a virtual Defy'));
  await click(button('Key 17'));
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
    await button('Try a virtual Defy').waitFor();
    await page.evaluate(() => {
      const devices = [window.unknown, new HIDDevice(0x35ef, 0x12), new HIDDevice(0, 0, 5)];
      navigator.hid.getDevices = async () => devices;
      navigator.hid.onconnect();
    });
    await page.waitForFunction(() => window.reports.length >= 4);
    assert.equal(await page.evaluate(() => !!window.unknown.wasOpened), false);
    assert.deepEqual(await page.evaluate(() => window.reports.sort()),
      [[0, 64], [0, 64], [5, 20], [5, 20]]);
  } else {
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
        'Dygma Defy': ['dygma-defy-neuron-wireless.bin', 'dygma-defy-neuron-wireless-keyscanner.bin'],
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
