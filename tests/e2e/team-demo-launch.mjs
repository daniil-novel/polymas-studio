import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { addAbortListener, once } from 'node:events';
import { mkdtemp, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import process from 'node:process';
import { setTimeout as delay } from 'node:timers/promises';
import { URL, URLSearchParams } from 'node:url';

const account = {
  login: 'demo.lead',
  displayName: 'Кирилл Аверин',
  seat: 'lead',
  grade: 'Lead',
  details: 'Синтетический профиль руководителя. Проверка только в локальном учебном прогоне.',
};
const directory = await mkdtemp(join(tmpdir(), 'polymas-launch-test-'));
const profile = join(directory, 'account.json');
await writeFile(profile, JSON.stringify(account), { mode: 0o600 });
const launcher = spawn(process.execPath, ['scripts/team-demo.mjs', '--profile', profile], {
  env: process.env, stdio: ['ignore', 'pipe', 'pipe'], windowsHide: true,
});
const exited = once(launcher, 'exit');
let output = '';
launcher.stdout.setEncoding('utf8').on('data', (data) => { output += data; });
launcher.stderr.resume();
const timeout = globalThis.AbortSignal.timeout(90_000);
const cleanup = addAbortListener(timeout, () => launcher.kill());
const http = globalThis.fetch;

try {
  while (!output.includes('Исполнитель  ')) {
    assert.equal(launcher.exitCode, null, 'Launcher must remain running');
    await delay(100, undefined, { signal: timeout });
  }

  const field = (label) => {
    const line = output.split('\n').find((entry) => entry.startsWith(label + '  '));
    assert.ok(line, 'Launcher should identify each local destination');
    return line.slice(label.length).trim();
  };
  const studio = new URL(field('Studio'));
  const portal = new URL(field('Участник'));
  const token = new URLSearchParams(studio.hash.slice(1)).get('connect');
  const login = field('Учебный логин');
  const code = field('Код сессии');
  assert.equal(login, account.login);
  assert.equal(portal.hostname, '127.0.0.1');
  assert.ok(token);
  const studioUrl = new URL('/', studio);
  for (let attempt = 0; attempt < 50; attempt += 1) {
    try {
      if ((await http(studioUrl, { signal: timeout })).ok) break;
    } catch { /* Wait for the process to accept connections. */ }
    await delay(100, undefined, { signal: timeout });
  }
  assert.equal((await http(studioUrl, { signal: timeout })).status, 200);

  const owner = 'http://127.0.0.1:8787/api/team-studies/' + portal.pathname.split('/').at(-1);
  const ownerRequest = async (path, body) => {
    const response = await http(owner + path, {
      method: body === undefined ? 'GET' : 'POST',
      headers: { authorization: 'Bearer ' + token, 'content-type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: timeout,
    });
    assert.ok(response.ok, 'Expected authorized demo control action');
    return response.json();
  };

  let study = await ownerRequest('');
  const member = study.value.members.find((seat) => seat.id === account.seat);
  assert.equal(member.participantName, account.displayName);
  assert.equal(member.source, 'human');
  assert.equal(member.grade, 'Lead');
  for (let turn = 0; turn < 5; turn += 1) {
    study = await ownerRequest('/next', { revision: study.revision });
  }
  assert.equal(study.value.waitingFor, 'lead');

  const protectedPage = await http(portal, { redirect: 'manual', signal: timeout });
  assert.equal(protectedPage.status, 303);
  const authenticated = await http(new URL('/demo/sign-in', portal), {
    method: 'POST',
    headers: { origin: portal.origin },
    body: new URLSearchParams({ login, code, next: portal.pathname }),
    redirect: 'manual',
    signal: timeout,
  });
  assert.equal(authenticated.status, 303);
  const cookie = authenticated.headers.get('set-cookie');
  assert.ok(cookie?.includes('HttpOnly'));
  const credential = cookie.split(';')[0];
  const endpoint = new URL(portal.pathname.replace('/participate/', '/api/study-participant/'), portal);
  const response = await http(endpoint, { headers: { cookie: credential }, signal: timeout });
  assert.equal(response.status, 200);
  const view = await response.json();
  assert.equal(view.member.name, account.displayName);
  assert.equal(view.member.role, 'TechLead');
  assert.ok(view.waiting?.topic);
  const answer = await http(endpoint, {
    method: 'POST',
    headers: { cookie: credential, origin: portal.origin, 'content-type': 'application/json' },
    body: JSON.stringify({
      revision: view.revision,
      text: 'Учебный руководитель подтвердил ограниченный пилот.',
      respond: true, confirmed: true, criterion: 'Условие отката проверено',
    }),
    signal: timeout,
  });
  assert.equal(answer.status, 200);
  const finished = await ownerRequest('');
  assert.equal(finished.value.waitingFor, null);
  const record = finished.value.records.at(-1);
  assert.equal(record.actor, account.displayName);
  assert.equal(record.source, 'human');
  assert.equal(record.kind, 'approved');
  process.stdout.write('Fresh demo launch, custom Lead sign-in and decision verified.\n');
} finally {
  cleanup[Symbol.dispose]();
  launcher.kill();
  await exited;
}
