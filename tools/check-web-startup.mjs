#!/usr/bin/env node
// Load each browser bundle in headless Chrome and fail when an app panics or reports that it
// failed to start. SwiftShader provides WebGL2 without a GPU.
//
// Usage: node tools/check-web-startup.mjs <dist/web directory> [app...]
import { spawn } from 'node:child_process';
import { createReadStream, mkdtempSync, rmSync, statSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { extname, join, normalize, resolve, sep } from 'node:path';

const [root, ...requested] = process.argv.slice(2);
if (!root) {
    console.error('usage: check-web-startup.mjs <dist/web directory> [app...]');
    process.exit(2);
}
const apps = requested.length ? requested : ['keydeck', 'values', 'letters'];
const chrome = process.env.CHROME ?? 'google-chrome';
const SETTLE_MS = Number(process.env.STARTUP_SETTLE_MS ?? 20_000);

const types = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.css': 'text/css', '.json': 'application/json' };
const base = resolve(root);
const server = createServer((request, response) => {
    const path = normalize(join(base, decodeURIComponent(new URL(request.url, 'http://x').pathname)));
    if (!path.startsWith(base + sep)) {
        response.writeHead(403).end();
        return;
    }
    try {
        if (!statSync(path).isFile()) throw new Error('not a file');
    } catch {
        response.writeHead(404).end();
        return;
    }
    response.writeHead(200, { 'content-type': types[extname(path)] ?? 'application/octet-stream' });
    createReadStream(path).pipe(response);
});
await new Promise(done => server.listen(0, '127.0.0.1', done));
const sitePort = server.address().port;

const profile = mkdtempSync(join(tmpdir(), 'web-startup-'));
const browser = spawn(chrome, [
    '--headless=new', '--disable-gpu', '--enable-unsafe-swiftshader', '--no-first-run',
    '--no-default-browser-check', '--remote-debugging-port=0', `--user-data-dir=${profile}`, 'about:blank',
], { stdio: ['ignore', 'ignore', 'pipe'] });
const debuggerUrl = await new Promise((done, fail) => {
    let output = '';
    browser.stderr.on('data', chunk => {
        output += chunk;
        const match = output.match(/DevTools listening on (ws:\/\/\S+)/);
        if (match) done(match[1]);
    });
    browser.on('exit', code => fail(new Error(`Chrome exited (${code}) before it was ready:\n${output}`)));
});

const socket = new WebSocket(debuggerUrl);
await new Promise((done, fail) => { socket.onopen = done; socket.onerror = fail; });
let nextId = 1;
const pending = new Map();
const listeners = new Set();
socket.onmessage = message => {
    const data = JSON.parse(message.data);
    if (data.id && pending.has(data.id)) {
        pending.get(data.id)(data);
        pending.delete(data.id);
    } else {
        for (const listener of listeners) listener(data);
    }
};
function send(method, params = {}, sessionId) {
    const id = nextId++;
    socket.send(JSON.stringify({ id, method, params, sessionId }));
    return new Promise(done => pending.set(id, done));
}

let failed = false;
for (const app of apps) {
    const { result: { targetId } } = await send('Target.createTarget', { url: 'about:blank' });
    const { result: { sessionId } } = await send('Target.attachToTarget', { targetId, flatten: true });
    const problems = [];
    const listener = data => {
        if (data.sessionId !== sessionId) return;
        if (data.method === 'Runtime.exceptionThrown') {
            problems.push(data.params.exceptionDetails.exception?.description ?? data.params.exceptionDetails.text);
        } else if (data.method === 'Runtime.consoleAPICalled' && data.params.type === 'error') {
            const text = data.params.args.map(arg => arg.value ?? arg.description ?? '').join(' ');
            if (/panicked at|RuntimeError/.test(text)) problems.push(text);
        }
    };
    listeners.add(listener);
    await send('Runtime.enable', {}, sessionId);
    await send('Page.enable', {}, sessionId);
    await send('Page.navigate', { url: `http://127.0.0.1:${sitePort}/${app}/index.html?webgl` }, sessionId);
    await new Promise(done => setTimeout(done, SETTLE_MS));
    const { result } = await send('Runtime.evaluate', {
        expression: `JSON.stringify({ text: document.body.innerText.slice(0, 500), canvas: !!document.querySelector('canvas') })`,
        returnByValue: true,
    }, sessionId);
    const page = JSON.parse(result.result.value);
    if (/failed to start/i.test(page.text)) problems.push(page.text);
    if (!page.canvas) problems.push('the page has no canvas');
    listeners.delete(listener);
    await send('Target.closeTarget', { targetId });
    if (problems.length) {
        failed = true;
        console.error(`error: ${app} did not start:\n  ${problems.map(p => p.split('\n').slice(0, 3).join(' | ').slice(0, 400)).join('\n  ')}`);
    } else {
        console.log(`ok: ${app} started`);
    }
}

socket.close();
browser.kill();
server.close();
rmSync(profile, { recursive: true, force: true });
process.exit(failed ? 1 : 0);
