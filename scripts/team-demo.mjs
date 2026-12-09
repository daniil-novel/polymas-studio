import { Buffer } from 'node:buffer';
import { spawn } from 'node:child_process';
import { createHash, randomBytes, timingSafeEqual } from 'node:crypto';
import { mkdtemp, readFile } from 'node:fs/promises';
import { createServer, request } from 'node:http';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import process from 'node:process';
import { setTimeout as delay } from 'node:timers/promises';
import { URL, URLSearchParams, fileURLToPath } from 'node:url';

const HOST = '127.0.0.1';
const DAEMON_PORT = 8787;
const APP_PORT = 1420;
const LOGIN_PORT = 1431;
const COOKIE = 'polymas_demo';
const SESSION_SECONDS = 1800;
const demoAccount = {
  login: 'demo.participant',
  displayName: 'Мария Озерова',
  seat: 'po',
  grade: 'Lead',
  details: 'Вымышленный учебный участник, который отвечает за цель команды.',
};

function checkProfile(profile) {
  if (
    !profile || typeof profile !== 'object'
    || typeof profile.login !== 'string' || !/^[a-zA-Z0-9_.-]{1,60}$/.test(profile.login)
    || typeof profile.displayName !== 'string' || profile.displayName.length > 120 || !profile.displayName.trim()
    || typeof profile.seat !== 'string' || !/^(po|lead|a[1-3]|d[1-9]|ops|qa[12]|support[12])$/.test(profile.seat)
    || typeof profile.grade !== 'string' || !profile.grade.trim() || Buffer.byteLength(profile.grade) > 80
    || typeof profile.details !== 'string' || profile.details.length > 3000
    || [...profile.displayName].some((char) => char.charCodeAt(0) < 32 || char.charCodeAt(0) === 127)
  ) {
    throw new Error('В профиле нужны login, displayName, seat, grade и details');
  }
  return profile;
}

function safeHtml(value) {
  return String(value).replace(/[&<>"']/g, (char) => ({
    '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
  })[char]);
}

function send(res, status, body, type = 'text/plain; charset=utf-8') {
  res.writeHead(status, {
    'content-type': type,
    'cache-control': 'no-store',
    'x-content-type-options': 'nosniff',
    'referrer-policy': 'same-origin',
    'content-security-policy': "default-src 'none'; form-action 'self'; frame-ancestors 'none'; style-src 'unsafe-inline'",
  });
  res.end(body);
}

function redirect(res, path, cookie) {
  res.writeHead(303, {
    location: path,
    'cache-control': 'no-store',
    'referrer-policy': 'same-origin',
    ...(cookie ? { 'set-cookie': cookie } : {}),
  });
  res.end();
}

function loginPage(res, profile, next, failed = false) {
  const submitted = next ? '<button type="submit">Войти в учебный аккаунт</button>' : '';
  const description = next
    ? 'Вход действует только для локального учебного прогона.'
    : 'Откройте ссылку участника из PolyMAS Studio, чтобы войти в прогон.';
  send(res, failed ? 401 : 200, '<!doctype html><html lang="ru"><head><meta charset="utf-8">'
    + '<meta name="viewport" content="width=device-width, initial-scale=1">'
    + '<title>Учебный аккаунт PolyMAS</title><style>body{background:#101820;color:#eef6fa;font:17px system-ui;margin:0;padding:4rem 1rem}'
    + 'main{margin:auto;max-width:38rem;background:#1e2d38;padding:2rem;border-radius:12px}'
    + 'label{display:block;margin:1rem 0}input,button{box-sizing:border-box;font:inherit;width:100%;padding:.55rem}'
    + 'button{background:#a3e6bf;color:#111;cursor:pointer}p{line-height:1.55;white-space:pre-wrap}'
    + '</style></head><body><main><h1>Учебный аккаунт PolyMAS</h1>'
    + '<p>' + safeHtml(profile.displayName) + ' · ' + safeHtml(profile.grade) + '</p>'
    + '<p>' + safeHtml(profile.details) + '</p><p>' + description + '</p>'
    + (failed ? '<p role="alert">Проверьте учебный логин и код.</p>' : '')
    + (next ? '<form method="post" action="/demo/sign-in"><input type="hidden" name="next" value="' + safeHtml(next) + '">'
      + '<label for="login">Учебный логин</label><input id="login" name="login" required autocomplete="username">'
      + '<label for="code">Учебный код входа</label><input id="code" name="code" required type="password" maxlength="128" autocomplete="off">'
      + submitted + '</form>' : '')
    + '</main></body></html>', 'text/html; charset=utf-8');
}

async function smallBody(req) {
  const chunks = [];
  let size = 0;
  for await (const chunk of req) {
    size += chunk.length;
    if (size > 32_768) throw new Error('Превышен размер запроса');
    chunks.push(chunk);
  }
  return Buffer.concat(chunks).toString('utf8');
}

const studyPath = /^\/participate\/[a-zA-Z0-9_-]{1,160}$/;
const dataPath = /^\/api\/study-participant\/[a-zA-Z0-9_-]{1,160}(?:\/export)?$/;
const digest = (value) => createHash('sha256').update(value).digest();

function relay(req, res, daemonPort, origin, relayKey, profile, body) {
  const upstream = request({
    hostname: HOST,
    port: daemonPort,
    method: req.method,
    path: req.url,
    headers: {
      origin,
      'x-polymas-relay': relayKey,
      'x-polymas-subject': profile.login,
      ...(req.method === 'POST'
        ? { 'content-type': 'application/json', 'content-length': Buffer.byteLength(body) } : {}),
    },
  }, (incoming) => {
    res.writeHead(incoming.statusCode ?? 502, {
      ...incoming.headers,
      'cache-control': 'no-store',
      'referrer-policy': 'same-origin',
    });
    incoming.pipe(res);
  });
  upstream.on('error', () => send(res, 502, 'Служба PolyMAS недоступна'));
  upstream.end(body);
}

async function runAccount({ port, daemonPort, relayKey, code, profile }) {
  if (!Number.isInteger(port) || port < 1 || port > 65535
    || !/^[a-zA-Z0-9]{48,256}$/.test(relayKey ?? '')
    || !/^[a-zA-Z0-9_-]{24,128}$/.test(code ?? '')) {
    throw new Error('Проверьте локальный порт и сгенерированные ключи учебной сессии');
  }
  const origin = 'http://' + HOST + ':' + port;
  let session;
  let failures = 0;
  let blockedUntil = 0;
  const server = createServer(async (req, res) => {
    try {
      if (req.headers.host !== new URL(origin).host || !req.url?.startsWith('/')
        || req.url.startsWith('//') || req.url.includes('\\')) {
        send(res, 400, 'Требуется локальный адрес');
        return;
      }
      if (req.method === 'POST' && req.headers.origin !== origin) {
        send(res, 403, 'Запрос разрешён с локальной страницы');
        return;
      }
      const url = new URL(req.url, origin);
      const page = url.pathname;
      if (page === '/demo' && req.method === 'GET') {
        const next = url.searchParams.get('next');
        loginPage(res, profile, next && studyPath.test(next) ? next : null);
        return;
      }
      if (page === '/demo/sign-in' && req.method === 'POST') {
        if (Date.now() < blockedUntil) {
          send(res, 429, 'Повторите вход через минуту');
          return;
        }
        const form = new URLSearchParams(await smallBody(req));
        const next = form.get('next') ?? '';
        if (!studyPath.test(next)) {
          send(res, 400, 'Не выбран учебный прогон');
          return;
        }
        const supplied = form.get('code') ?? '';
        if (form.get('login') !== profile.login || !timingSafeEqual(digest(supplied), digest(code))) {
          failures += 1;
          if (failures === 5) { blockedUntil = Date.now() + 60_000; failures = 0; }
          loginPage(res, profile, next, true);
          return;
        }
        failures = 0;
        session = { id: randomBytes(32).toString('hex'), expiry: Date.now() + SESSION_SECONDS * 1000 };
        redirect(res, next, COOKIE + '=' + session.id + '; HttpOnly; SameSite=Strict; Path=/; Max-Age=' + SESSION_SECONDS);
        return;
      }
      if (!studyPath.test(page) && !dataPath.test(page) && page !== '/participate.js') {
        send(res, 404, 'Страница не найдена');
        return;
      }
      const cookie = (req.headers.cookie ?? '').split(';').map((entry) => entry.trim())
        .find((entry) => entry.startsWith(COOKIE + '='))?.slice(COOKIE.length + 1);
      const authenticated = session && session.expiry > Date.now() && cookie
        && timingSafeEqual(digest(cookie), digest(session.id));
      if (!authenticated) {
        if (req.method === 'GET' && studyPath.test(page)) {
          redirect(res, '/demo?next=' + encodeURIComponent(page));
        } else {
          send(res, 401, 'Войдите в учебный аккаунт');
        }
        return;
      }
      if (!['GET', 'POST'].includes(req.method) || (req.method === 'POST' && !dataPath.test(page))) {
        send(res, 405, 'Метод недоступен');
        return;
      }
      const body = req.method === 'POST' ? await smallBody(req) : '';
      relay(req, res, daemonPort, origin, relayKey, profile, body);
    } catch {
      send(res, 400, 'Запрос учебного аккаунта отклонён');
    }
  });
  await new Promise((resolveListen, rejectListen) => {
    server.once('error', rejectListen);
    server.listen(port, HOST, resolveListen);
  });
  return server;
}

function options(argv) {
  const result = {};
  for (let index = 0; index < argv.length; index += 1) {
    const key = argv[index];
    if (key === '--relay-only') result.relayOnly = true;
    else if (key === '--profile' || key === '--codex') {
      const value = argv[index + 1];
      if (!value || value.startsWith('--')) throw new Error('Требуется путь после ' + key);
      result[key.slice(2)] = resolve(value);
      index += 1;
    } else {
      throw new Error('Неизвестный параметр ' + key);
    }
  }
  return result;
}

async function daemonRequest(path, token, body) {
  const headers = { Authorization: 'Bearer ' + token };
  const response = await globalThis.fetch('http://' + HOST + ':' + DAEMON_PORT + path, {
    headers: body === undefined ? headers : { ...headers, 'Content-Type': 'application/json' },
    method: body === undefined ? 'GET' : 'POST',
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: globalThis.AbortSignal.timeout(6000),
  });
  if (!response.ok) throw new Error('Служба PolyMAS ответила ' + response.status);
  return response.json();
}

async function waitReady(child, token) {
  for (let attempt = 0; attempt < 900; attempt += 1) {
    if (child.exitCode !== null || child.signalCode !== null) {
      throw new Error('Служба завершилась при запуске');
    }
    try {
      return await daemonRequest('/api/state', token);
    } catch {
      await delay(500);
    }
  }
  throw new Error('Истёк срок запуска PolyMAS');
}

async function launch(input, profile) {
  const repo = fileURLToPath(new URL('../', import.meta.url));
  const workspace = await mkdtemp(join(tmpdir(), 'polymas-team-demo-'));
  const relayKey = randomBytes(32).toString('hex');
  const code = randomBytes(18).toString('base64url');
  const control = randomBytes(32).toString('hex');
  const origin = 'http://' + HOST + ':' + LOGIN_PORT;
  const server = await runAccount({ port: LOGIN_PORT, daemonPort: DAEMON_PORT, relayKey, code, profile });
  const children = [];
  const stop = () => {
    for (const child of children) child.kill();
    server.close();
  };
  const start = (command, args, env = process.env) => {
    const child = spawn(command, args, { cwd: repo, env, stdio: 'inherit', windowsHide: true });
    child.on('error', (error) => {
      process.stderr.write(error.message + '\n');
      stop();
      process.exitCode = 1;
    });
    children.push(child);
    return child;
  };
  process.once('SIGINT', stop);
  process.once('SIGTERM', stop);
  try {
    const serviceArgs = ['--workspace', workspace, '--port', String(DAEMON_PORT), '--dev', '--demo-participant'];
    serviceArgs.push(...(input.codex ? ['--codex', input.codex] : ['--demo-executor']));
    const env = {
      ...process.env,
      POLYMAS_CONTROL_TOKEN: control,
      POLYMAS_PARTICIPANT_ORIGIN: origin,
      POLYMAS_PARTICIPANT_RELAY_KEY: relayKey,
    };
    const binary = process.env.POLYMAS_DEMO_DAEMON;
    if (!binary) {
      const build = start('cargo', ['build', '--quiet', '-p', 'polymas-daemon', '--bin', 'polymas-daemon']);
      const status = await new Promise((resolveExit) => build.once('close', resolveExit));
      if (status !== 0) throw new Error('Сборка службы завершилась ошибкой');
    }
    const executable = binary ? resolve(binary) : join(
      repo, 'target', 'debug', process.platform === 'win32' ? 'polymas-daemon.exe' : 'polymas-daemon',
    );
    const daemon = start(executable, serviceArgs, env);
    await waitReady(daemon, control);
    const frontend = start(process.execPath, [join(repo, 'node_modules', 'vite', 'bin', 'vite.js'), '--host', HOST, '--port', String(APP_PORT), '--strictPort']);
    frontend.once('exit', (status) => {
      if (status && !frontend.killed) {
        process.stderr.write('Учебный интерфейс завершился при запуске. Проверьте порт ' + APP_PORT + '\n');
        stop();
        process.exitCode = 1;
      }
    });
    const setup = await daemonRequest('/api/team-studies', control);
    const study = await daemonRequest('/api/team-studies', control, {
      case: setup.case, settings: setup.settings, mode: 'hybrid',
    });
    const assigned = await daemonRequest('/api/team-studies/' + study.value.id + '/participants', control, {
      revision: study.revision, subject: profile.login, memberId: profile.seat,
      displayName: profile.displayName, grade: profile.grade,
    });
    process.stdout.write('\nУчебный прогон ' + study.value.id
      + '\nStudio  http://' + HOST + ':' + APP_PORT + '/#connect=' + control
      + '\nУчастник  ' + assigned.url
      + '\nУчебный логин  ' + profile.login
      + '\nКод сессии  ' + code
      + '\nИсполнитель  ' + (input.codex ? 'установленный Codex CLI' : 'учебный симулятор без подписки') + '\n\n');
  } catch (error) {
    stop();
    throw error;
  }
}

async function main() {
  const input = options(process.argv.slice(2));
  const profile = checkProfile(input.profile ? JSON.parse(await readFile(input.profile, 'utf8')) : demoAccount);
  if (input.relayOnly) {
    const origin = new URL(process.env.POLYMAS_PARTICIPANT_ORIGIN);
    if (origin.protocol !== 'http:' || origin.hostname !== HOST || origin.origin !== process.env.POLYMAS_PARTICIPANT_ORIGIN) {
      throw new Error('Реле для учебного аккаунта доступно только на локальном адресе');
    }
    await runAccount({
      port: Number(origin.port), daemonPort: DAEMON_PORT, profile,
      relayKey: process.env.POLYMAS_PARTICIPANT_RELAY_KEY,
      code: process.env.POLYMAS_DEMO_LOGIN_CODE,
    });
  } else {
    await launch(input, profile);
  }
}

main().catch((error) => {
  process.stderr.write(error.message + '\n');
  process.exitCode = 1;
});
