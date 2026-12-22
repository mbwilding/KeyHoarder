// Run from the project root with Node 24 and --experimental-vm-modules.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { EventEmitter } from 'node:events';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { dirname, join } from 'node:path/posix';
import { createContext, SourceTextModule, SyntheticModule } from 'node:vm';
import { crc32 } from 'node:zlib';

const revision = '9ec3931d1bb28e31dc90676f351f2d5bcf2933af';
const release = 'official/Firmware-release/Defy/Wireless Neuron/2.6.0/';
const hex = readFileSync(release + 'Wireless_neuron.hex');
const stock = readFileSync(release + 'keyscanner.bin');
const digest = data => createHash('sha256').update(data).digest('hex');
assert.equal(digest(hex), '786e733734d1680d2929b780a0007c140bf91345a5ca5a790627b90125c19678');
assert.equal(digest(stock), 'ce6512eb2eea0f8669357e074ebb335ee3dc1698445ce0db55a467012924f25d');

const noop = () => {};
const log = { info: noop, warn: noop, error: noop, table: noop };
async function flasher(name, transport) {
    const context = createContext({ Buffer, console: log });
    let calls = 0;
    const mocks = {
        'electron-log/renderer': { default: log },
        './types': { HexType: undefined, SealType: undefined },
        '../types': { HexType: undefined },
        'easy-crc': { crc32: (type, data) => {
            assert.equal(type, 'CRC-32');
            return crc32(data);
        } },
        '../../../main/utils/delay': { delay: async () => assert.ok(++calls < 5000) },
        ...transport,
    };
    function load(identifier) {
        const source = execFileSync('git', ['-C', 'official/Bazecor', 'show',
            revision + ':src/api/flash/' + identifier + '.ts'], { encoding: 'utf8' });
        return new SourceTextModule(stripTypeScriptTypes(source, { mode: 'transform' }),
            { identifier, context });
    }
    const entry = load('defyFlasher/' + name);
    await entry.link((path, parent) => {
        const mock = mocks[path];
        if (mock) {
            return new SyntheticModule(Object.keys(mock), function () {
                for (const [key, value] of Object.entries(mock)) this.setExport(key, value);
            }, { context });
        }
        assert.match(path, /^\.\.?\//);
        return load(join(dirname(parent.identifier), path));
    });
    await entry.evaluate();
    return entry.namespace.default;
}

async function neuron() {
    const commands = [];
    const port = { close: () => commands.push('close') };
    const send = (data, device) => {
        assert.equal(device, port);
        commands.push(data);
        return Buffer.from('A');
    };
    const controller = await flasher('NRf52833-flasher', {
        '../serialConnection': { serialConnection: async () => port, rawCommand: send, noWaitCommand: send },
    });
    const lines = hex.toString('ascii').trim().split(/\s+/).map(line => line.slice(1));
    await controller.flash(lines, noop, (error, ok) => commands.push(error ?? ok), false);
    assert.equal(commands.shift(), 'E00027000,0004b000#');
    const chunks = [];
    const word = number => number.toString(16).padStart(8, '0');
    let address = 0x27000;
    while (commands[0]?.startsWith('U')) {
        const [upload, bytes, write] = commands.splice(0, 3);
        assert.ok(Buffer.isBuffer(bytes) && bytes.length > 0 && bytes.length <= 4096);
        assert.equal(upload, 'U' + word(bytes.length) + '#');
        assert.equal(write, 'W' + word(address) + ',' + word(bytes.length) + '#');
        chunks.push(bytes);
        address += bytes.length;
        assert.ok(address <= 0x72000);
    }
    assert.deepEqual(commands, ['S#', true, 'close']);
    assert.equal(digest(Buffer.concat(chunks)), '1c84ea8e17a5e8d74a6e7885f63d924027bb403782a0e86d86d740449e0b7c06');
    console.log('Neuron restored in simulation, %d bytes', address - 0x27000);
}

function valid(image) {
    const header = Buffer.from(image.subarray(0, 28));
    header.writeUInt32LE(0, 8);
    if (crc32(header) !== image.readUInt32LE(8) || image.readUInt32LE(12) !== 0x6000) return false;
    const end = 4096 + image.readUInt32LE(16);
    return end <= image.length && crc32(image.subarray(4096, end)) === image.readUInt32LE(20);
}

async function halves(target, images, expectedWrites, force = false) {
    const sides = [];
    class SerialPort {
        static list = async () => [{ path: 'model', vendorId: '35ef' }];
        isOpen = true;
        pipe(parser) { this.parser = parser; return parser; }
        close() { this.isOpen = false; }
        drain() {}
        removeAllListeners() {}
        destroy() {}
        write(data) {
            const side = sides.at(-1);
            const expected = side.requests.shift();
            assert.ok(this.isOpen && expected, 'Unexpected command');
            if (expected === 'packet') {
                assert.equal(data.length, 268);
                assert.equal(data.readUInt32LE(0), 0x5000 + side.offset);
                assert.equal(data.readUInt32LE(4), 256);
                const bytes = data.subarray(8, 264);
                assert.equal(crc32(bytes), data.readUInt32LE(264));
                if (side.offset % 4096 === 0) {
                    side.flash.fill(0xff, side.offset, side.offset + 4096);
                    side.erases++;
                }
                bytes.copy(side.flash, side.offset);
                side.offset += bytes.length;
            } else {
                assert.equal(data, 'upgrade.keyscanner.' + expected);
                if (expected === 'sendWrite ') return;
                if (expected === 'validate\n') {
                    assert.ok(valid(side.flash) && side.flash.subarray(0, target.length).equals(target));
                }
            }
            const answer = side.responses.shift();
            for (const line of [answer, '.']) {
                if (line !== null) this.parser.emit('data', Buffer.from(line ?? 'true '));
            }
        }
    }
    const Side = await flasher('sideFlasher', {
        serialport: { SerialPort },
        '@serialport/parser-delimiter': { DelimiterParser: EventEmitter },
    });
    const updater = new Side(target);
    for (const [id, name] of ['right', 'left'].entries()) {
        const image = images[id];
        const rewrite = expectedWrites[id];
        const flash = Buffer.alloc(54 * 4096, 0xff);
        image.copy(flash);
        const requests = ['isConnected ' + id + '\n', 'isBootloader ' + id + '\n',
            'begin ' + id + '\n', 'getInfo\n', 'getWriteSize\n'];
        const info = '1 20480 ' + image.readUInt32LE(24) + ' ' + image.readUInt32LE(20) + ' true ';
        const responses = ['true ', String(!valid(flash)), 'true ', info, null];
        if (rewrite) {
            for (let i = 0; i < target.length; i += 256) requests.push('sendWrite ', 'packet');
            requests.push('validate\n');
        }
        requests.push('finish\n');
        sides.push({ requests, responses, flash, offset: 0, erases: 0 });
        const result = await updater.flashSide('model', name, noop, 'wireless', force);
        assert.equal(result.error, false);
        assert.deepEqual(requests, []);
        assert.equal(sides[id].erases, rewrite ? Math.ceil(target.length / 4096) : 0);
        const expected = rewrite ? target : image;
        assert.ok(flash.subarray(0, expected.length).equals(expected));
        assert.equal(valid(flash), rewrite || valid(image));
        if (rewrite) {
            const end = sides[id].erases * 4096;
            assert.ok(flash.subarray(target.length, end).every(byte => byte === 0xff));
            if (image.length > end) assert.ok(flash.subarray(end, image.length).equals(image.subarray(end)));
        }
    }
    const result = sides.map(side => side.flash);
    console.log(force ? 'Forced' : 'Normal', target === stock ? 'Stock' : 'Lab', 'right and left blocks written',
        sides.map(side => side.offset / 256), 'valid after update', result.map(valid));
    return result;
}

await neuron();
const candidates = process.argv.slice(2);
if (!candidates.length) candidates.push('target/half/defy-wired-lab.bin', 'target/half/defy-keys-lab.bin');
for (const path of candidates) {
    const candidate = readFileSync(path);
    assert.ok(valid(candidate) && valid(stock));
    assert.notEqual(candidate.readUInt32LE(20), stock.readUInt32LE(20));
    const installed = await halves(candidate, [stock, stock], [true, true]);
    const restored = await halves(stock, installed, [true, true]);
    await halves(stock, [restored[0], installed[1]], [false, true]);
    const interrupted = Buffer.from(installed[1]);
    stock.copy(interrupted, 0, 0, 4096);
    const erased = Buffer.alloc(4096, 0xff);
    assert.ok(!valid(interrupted) && !valid(erased));
    await halves(stock, [erased, interrupted], [true, false]);
}

const torn = [23, 24].map(written => {
    const flash = Buffer.from(stock);
    flash.fill(0xff, written, 256);
    assert.ok(!valid(flash));
    return flash;
});
const retried = await halves(stock, torn, [true, false]);
assert.ok(valid(retried[0]) && !valid(retried[1]));
await halves(stock, retried, [true, true], true);
