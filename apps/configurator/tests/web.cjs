// Run after cargo web build with playwright-core and Chrome installed.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('playwright-core');

const root = path.resolve(__dirname, '../../../target/web');
const origin = 'http://localhost';

async function click(locator) {
  await locator.waitFor({ state: 'visible' });
  await locator.click({ force: true });
}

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
  await click(button('Install firmware'));
  const dygma = name.startsWith('Dygma ');
  const brand = button(dygma ? '2 models Dygma' : '2 models ZSA');
  await brand.waitFor();
  assert.equal(await button('Select ' + name).count(), 0);
  await click(brand);
  await button('Select ' + name).waitFor();
  assert.equal(await button('Select Dygma Defy Wired').count(), Number(dygma));
  assert.equal(await button('Select Dygma Defy Wireless').count(), Number(dygma));
  for (const label of ['Select ' + name, 'Get latest firmware']) {
    await click(button(label));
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
        'https://github.com/wildingstudios/KeyHoarder/blob/main/DISCLAIMER.md');
      await click(risk);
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
      await click(start);
      const halves = button('Install both halves');
      await halves.waitFor();
      assert.ok(await halves.isEnabled());
      await click(risk);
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

async function corne(browser, mode) {
  const page = await browser.newPage({ locale: 'en-AU', viewport: { width: 1360, height: 980 } });
  page.setDefaultTimeout(15000);
  const errors = [];
  const requests = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.route('**/*', route => {
    const url = new URL(route.request().url());
    if (url.origin !== origin) return route.abort();
    const file = path.join(root, url.pathname === '/' ? 'index.html' : url.pathname);
    if (file.endsWith('.uf2')) {
      requests.push(path.basename(file));
      if (mode === 'corrupt' && file.endsWith('right.uf2')) {
        const body = fs.readFileSync(file);
        body[400] ^= 1;
        return route.fulfill({ body });
      }
    }
    return route.fulfill({ path: file });
  });
  await page.goto(origin);
  const button = name => page.getByRole('button', { name, exact: true });
  for (const name of ['Install firmware', '1 model Foostan', 'Select Corne Mini (36 keys)',
    mode === 'update' ? 'Keep pairing' : 'Pair both halves', 'Get latest firmware']) {
    await click(button(name));
  }
  const files = ['left', 'right'].map(side => 'foostan-corne-mini-36-' + side + '.uf2');
  const copyLabel = side => 'Copy UF2 · ' + side + ' half';
  const copy = side => button(copyLabel(side));
  if (mode === 'corrupt') {
    await page.getByText(/failed verification/).first().waitFor();
    assert.equal(await copy('Left').count(), 0);
    assert.deepEqual(requests, files);
    return page.close();
  }
  await copy('Right').waitFor();
  assert.deepEqual(requests, files);
  assert.ok(await copy('Right').isDisabled());
  await click(page.getByRole('checkbox', { name: 'I accept the risks of flashing firmware' }));
  await page.evaluate(() => { window.showDirectoryPicker = () => navigator.storage.getDirectory(); });
  await click(copy('Right'));
  await page.getByText('Choose the NICENANO drive with S140 6.1.1.').first().waitFor();
  await page.evaluate(async () => {
    const dir = await navigator.storage.getDirectory();
    const file = await dir.getFileHandle('INFO_UF2.TXT', { create: true });
    const stream = await file.createWritable();
    await stream.write('UF2 Bootloader 0.9.2\nBoard-ID: nRF52840-nicenano\nSoftDevice: S140 6.1.1\n');
    await stream.close();
  });
  let key;
  for (const [side, name] of [['Right', files[1]], ['Left', files[0]]]) {
    await click(copy(side));
    await page.getByRole('paragraph').filter({ hasText: copyLabel(side) }).waitFor();
    const written = Buffer.from(await page.evaluate(async () => {
      const dir = await navigator.storage.getDirectory();
      const file = await (await dir.getFileHandle('KEYBOARD.UF2')).getFile();
      const bytes = new Uint8Array(await file.arrayBuffer());
      await dir.removeEntry('KEYBOARD.UF2');
      return Array.from(bytes);
    }));
    const image = fs.readFileSync(path.join(root, 'firmware', name));
    if (mode === 'update') {
      assert.ok(written.equals(image));
      continue;
    }
    assert.equal(written.length, image.length + 512);
    const record = written.subarray(image.length);
    assert.equal(record.readUInt32LE(12), 0x97000);
    assert.equal(record.toString('ascii', 32, 40), 'KHSPLIT1');
    const secret = record.subarray(40, 72);
    assert.ok(!image.includes(secret));
    if (key) assert.ok(secret.equals(key));
    key = secret;
    for (let offset = 0; offset < image.length; offset += 512) {
      image.writeUInt32LE(written.length / 512, offset + 24);
    }
    assert.ok(written.subarray(0, image.length).equals(image));
  }
  assert.deepEqual(errors, []);
  await page.close();
  return key;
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
    const channel = {
      async startNotifications() {
        window.requests.push('subscribe');
        return this;
      },
      async writeValueWithResponse(bytes) {
        window.reports.push(Array.from(bytes));
        const reply = new Uint8Array(20);
        reply.set([3, bytes[1], bytes[2], 0, 1, 0]);
        this.value = new DataView(reply.buffer);
        this.oncharacteristicvaluechanged({ target: this });
      },
    };
    const device = {
      name: 'Corne Mini 1',
      gatt: {
        async connect() { this.connected = true; return this; },
        async getPrimaryService(uuid) {
          window.requests.push(uuid);
          return {
            async getCharacteristic(id) { window.requests.push(id); return channel; },
          };
        },
        disconnect() {
          this.connected = false;
          window.requests.push('disconnect');
          window.cleanedUp = !device.ongattserverdisconnected && !channel.oncharacteristicvaluechanged;
        },
      },
    };
    Object.defineProperty(navigator, 'bluetooth', {
      value: location.search === '?ble' ? {
        async requestDevice(options) { window.requests.push(options.filters); return device; },
      } : undefined,
    });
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
  const keyboards = button('Choose keyboard');
  // Rune mirrors controls for accessibility. The canvas handles pointer events.
  await page.goto(origin);
  await button('Dygma Defy Wireless (virtual)').waitFor();
  await click(button('Linux setup (udev)'));
  await button('Download rules').waitFor();
  const [download] = await Promise.all([
    page.waitForEvent('download'),
    click(button('Download rules')),
  ]);
  assert.equal(download.suggestedFilename(), '70-keyhoarder.rules');
  assert.match(download.url(), /^blob:/);
  const rules = fs.readFileSync(await download.path(), 'utf8');
  assert.ok(rules.includes('Corne Mini 5'));
  const published = path.join(root, download.suggestedFilename());
  if (fs.existsSync(published)) assert.equal(rules, fs.readFileSync(published, 'utf8'));
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write'], { origin });
  await click(button('Copy commands'));
  await page.waitForFunction(async () =>
    (await navigator.clipboard.readText()).includes('sudo udevadm control --reload && sudo udevadm trigger'));
  const commands = await page.evaluate(() => navigator.clipboard.readText());
  assert.match(commands, /^sudo install .*70-keyhoarder\.rules &&\n/);
  await click(button('Close'));
  await button('Download rules').waitFor({ state: 'hidden' });
  assert.equal(await button('Connect').count(), Number(hid));
  if (hid) {
    await page.waitForFunction(() => window.requests.includes("WebHID"));
    await click(button('Connect'));
    await page.getByText('Choose a supported keyboard running KeyHoarder.').first().waitFor();
    assert.equal(await page.evaluate(() => !!window.unknown.wasOpened), false);
    assert.deepEqual(await page.evaluate(() => window.requests),
      ['WebHID', [{ usagePage: 0xff60, usage: 0x61 }]]);
  } else {
    assert.deepEqual(await page.evaluate(() => window.requests), []);
  }
  assert.equal(await page.getByRole('link', { name: 'Quick start' }).count(), 0);
  assert.equal(await page.getByRole('link', { name: 'Discord' }).getAttribute('href'), 'https://discord.gg/Eu6tPhn8TH');
  assert.equal(await page.getByRole('link', { name: 'GitHub' }).getAttribute('href'), 'https://github.com/wildingstudios/KeyHoarder');
  const manifestPath = path.join(root, 'firmware', 'manifest.json');
  const desktop = fs.existsSync(manifestPath) && JSON.parse(fs.readFileSync(manifestPath)).desktop;
  const releases = 'https://github.com/wildingstudios/KeyHoarder/releases';
  const href = desktop
    ? `${releases}/download/v${desktop}/KeyHoarder-${desktop}-linux-x86_64.AppImage`
    : releases;
  const details = desktop
    ? `Download the KeyHoarder desktop app for Linux (${desktop}, .AppImage)`
    : 'Choose a desktop version of KeyHoarder on GitHub.';
  const desktopLink = page.getByRole('link', { name: 'Desktop', exact: true });
  const checkDesktopLink = async neighbour => {
    await neighbour.waitFor();
    assert.equal(await desktopLink.getAttribute('href'), href);
    assert.equal(await desktopLink.getAttribute('aria-description'), details);
    const link = await desktopLink.boundingBox();
    const anchor = await neighbour.boundingBox();
    assert.ok(Math.abs(link.y + link.height / 2 - anchor.y - anchor.height / 2) < 2);
    assert.ok(link.x >= 0 && link.x + link.width <= page.viewportSize().width);
    return link;
  };
  await checkDesktopLink(button('Language'));
  await click(button('Dygma Defy Wireless (virtual)'));
  await checkDesktopLink(keyboards);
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
  await click(button('Firmware'));
  await click(button('Install on another keyboard'));
  await button('2 models ZSA').waitFor();
  await click(button('Close'));
  await click(keyboards);
  await page.getByText('Unsaved changes').waitFor();
  await page.keyboard.press('Tab');
  await page.keyboard.press('Shift+Tab');
  await page.getByText('Unsaved changes').waitFor();
  await button('Install firmware').waitFor();
  await click(button('Details'));
  await page.getByText('86%', { exact: true }).waitFor();
  await click(button('Close'));
  assert.ok(await button('Discard changes').isEnabled());
  await click(button('Discard changes'));
  await page.getByRole('button', { name: 'Save changes', disabled: true }).waitFor();
  await click(keyboards);
  await button('Details').waitFor();
  assert.equal(await page.getByText('Unsaved changes').count(), 0);
  await click(button('Details'));
  await button('Close').scrollIntoViewIfNeeded();
  if (hid) {
    await click(button('Remove'));
    await button('Dygma Defy Wireless (virtual)').waitFor();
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
    await page.setViewportSize({ width: 320, height: 740 });
    await page.reload();
    const link = await checkDesktopLink(button('Language'));
    const connect = await button('Connect').boundingBox();
    assert.ok(link.x + link.width <= connect.x + connect.width + 1);
  } else {
    await click(button('Close'));
    await click(button('App settings'));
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
  await page.unroute('**/app_bg.wasm');
  await page.goto(origin + '/?ble');
  await click(button('Connect'));
  if (hid) {
    await button('USB or paired Bluetooth').waitFor();
    await click(button('Bluetooth'));
  }
  await page.waitForFunction(() => window.cleanedUp);
  const service = '43f5d816-1b02-47cc-807e-26474781a72c';
  const channel = '43f5d817-1b02-47cc-807e-26474781a72c';
  assert.deepEqual(await page.evaluate(() => window.requests.filter(r => r !== 'WebHID')),
    [[{ services: [service] }], service, channel, 'subscribe', 'disconnect']);
  const frames = await page.evaluate(() => window.reports);
  assert.equal(frames.length, 1);
  assert.equal(frames[0].length, 20);
  assert.deepEqual(frames[0].slice(0, 6), [3, 1, 0, 0, 1, 0]);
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
      const key = await corne(browser, 'pair');
      assert.ok(!(await corne(browser, 'pair')).equals(key));
      await corne(browser, 'update');
      await corne(browser, 'corrupt');
      console.log('Checked Corne Mini pairing, updates and damaged firmware in browser storage');
      const boards = {
        'Dygma Defy Wired': ['dygma-defy-wired-neuron.uf2', 'dygma-defy-wired-halves.bin'],
        'Dygma Defy Wireless': ['dygma-defy-neuron-wireless.bin', 'dygma-defy-neuron-wireless-keyscanner.bin'],
        'ZSA Moonlander': ['zsa-moonlander.bin'],
        'ZSA Voyager Classic': ['zsa-voyager-classic.bin'],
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
