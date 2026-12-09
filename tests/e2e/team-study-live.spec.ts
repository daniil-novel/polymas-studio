import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';
import { execFileSync } from 'node:child_process';

test('managed case uses the daemon, live team chats and all three exports', async ({ page }) => {
  const token = process.env.POLYMAS_STUDY_E2E_TOKEN;
  test.skip(!token, 'Run through the team study browser workflow with the local daemon');
  await page.setViewportSize({ width: 1440, height: 1100 });
  await page.goto('/#connect=' + encodeURIComponent(token ?? ''));
  await page.getByRole('button', { name: 'Сценарии команды', exact: true }).click();
  await page.getByRole('button', { name: 'Создать прогон', exact: true }).click();
  await expect(page.getByText('19 участников', { exact: false })).toBeVisible();
  await page.getByLabel('Пояснения к демо').check();
  await expect(page.getByRole('region', { name: 'Пояснение к демо' })).toContainText('Постановка целей');
  await page.getByText('Состав, навыки и портреты', { exact: true }).click();
  await expect(page.getByText('Виктор Астахов', { exact: false }).first()).toBeVisible();
  await expect(page.getByText('Диана Корнилова', { exact: false }).first()).toBeVisible();
  await page.screenshot({ path: test.info().outputPath('team-fictional-roster.png'), fullPage: true });
  await page.getByRole('button', { name: 'Изменить портрет TechLead', exact: true }).click();
  const member = page.getByRole('dialog', { name: 'Участник сценария · TechLead' });
  await member.getByLabel('Возраст', { exact: true }).fill('Около 45 лет');
  await member.getByRole('button', { name: 'Сохранить участника' }).click();
  await expect(member).toHaveCount(0);
  await page.getByText('Состав, навыки и портреты', { exact: true }).click();
  const start = page.getByRole('button', { name: 'Запустить моделирование' });
  await expect(start).toBeEnabled({ timeout: 20_000 });
  await start.click();
  const warning = page.getByRole('article').filter({ hasText: 'WARNING PSY-LEAD-01' });
  await expect(warning).toBeVisible({ timeout: 45_000 });
  for (const team of ['Разработка · Продукт', 'Разработка · Платформа',
    'Разработка · Интеграции', 'Качество и эксплуатация']) {
    await expect(page.getByRole('list', { name: 'Сообщения · ' + team }).getByRole('listitem').first())
      .toBeVisible();
  }
  await warning.getByText('Психологическая практика').click();
  await expect(warning.getByText('Амбидекстрическое лидерство')).toBeVisible();
  await warning.getByRole('button', { name: 'E5', exact: true }).click();
  await expect(page.locator('#study-event-5')).toHaveClass('selected');

  await page.getByText('Состав, навыки и портреты', { exact: true }).click();
  const availability = page.getByRole('button', { name: 'Изменить портрет Developer 6', exact: true });
  await availability.click();
  const alternative = page.getByRole('dialog', { name: 'Участник сценария · Developer 6' });
  await alternative.getByLabel('Доступен', { exact: true }).uncheck();
  await alternative.getByRole('button', { name: 'Сохранить участника' }).click();
  await expect(page.getByText('Руководитель · Амир Каримов · Developer 8', { exact: true })).toBeVisible();
  await page.getByText('Состав, навыки и портреты', { exact: true }).click();

  await page.screenshot({ path: test.info().outputPath('team-warning.png'), fullPage: true });

  await page.getByRole('button', { name: 'Применить в прогоне' }).click();
  await expect(page.getByRole('heading', { name: 'Пилот', exact: true })).toBeVisible();
  await start.click();
  await expect(page.getByRole('heading', { name: 'Итоговый отчёт' })).toBeVisible({ timeout: 35_000 });

  for (const [label, suffix] of [['Скачать .log', 'log'], ['Скачать .txt', 'txt'], ['Скачать PDF', 'pdf']]) {
    const [download] = await Promise.all([
      page.waitForEvent('download'),
      page.getByRole('button', { name: label, exact: true }).click(),
    ]);
    expect(download.suggestedFilename()).toMatch(new RegExp('[.]' + suffix + '$'));
    const file = test.info().outputPath('team-run.' + suffix);
    await download.saveAs(file);
    const bytes = await readFile(file);
    if (suffix === 'pdf') {
      expect(bytes.subarray(0, 5).toString()).toBe('%PDF-');
      const report = execFileSync('pdftotext', [file, '-'], { encoding: 'utf8' });
      expect(report).toContain('Отчёт о моделировании');
      expect(report).toContain('PSY-LEAD-01');
      expect(report).toContain('E5');
    } else {
      expect(bytes.toString('utf8')).toContain('PSY-LEAD-01');
    }
  }
  await page.screenshot({ path: test.info().outputPath('team-report.png'), fullPage: true });

  const previous = await page.getByLabel('Сохранённые прогоны').inputValue();
  await page.reload();
  await page.getByRole('button', { name: 'Сценарии команды', exact: true }).click();
  await page.getByLabel('Сохранённые прогоны').selectOption(previous);
  await expect(page.getByRole('heading', { name: 'Итоговый отчёт' })).toBeVisible();
  await page.getByRole('button', { name: 'Создать парный прогон' }).click();
  await expect(page.getByRole('table', { name: 'Сравнение прогонов' })).toBeVisible();
});

test('a participant signs in with a local test account and submits a scoped result', async ({ context, page, request }) => {
  const token = process.env.POLYMAS_STUDY_E2E_TOKEN;
  const code = process.env.POLYMAS_DEMO_LOGIN_CODE;
  test.skip(!token || !code, 'Requires the isolated account service');
  await page.goto('/#connect=' + encodeURIComponent(token ?? ''));
  await page.getByRole('button', { name: 'Сценарии команды', exact: true }).click();
  await page.getByRole('combobox', { name: 'Режим прогона', exact: true }).selectOption('hybrid');
  await page.getByRole('button', { name: 'Создать прогон', exact: true }).click();
  await page.getByText('Рабочие аккаунты участников').click();
  await page.getByRole('combobox', { name: 'Место в команде', exact: true }).selectOption('po');
  await page.getByLabel('Идентификатор OIDC (sub)').fill('demo.participant');
  await page.getByLabel('Имя сотрудника').fill('Мария Озерова');
  await page.getByLabel('Грейд').fill('Lead');
  await page.getByRole('button', { name: 'Назначить сотрудника' }).click();
  const url = await page.getByRole('link', { name: 'Ссылка для участника' }).getAttribute('href');
  expect(url).toBeTruthy();
  const endpoint = (url ?? '').replace('/participate/', '/api/study-participant/');
  expect((await request.get(endpoint)).status()).toBe(401);

  const start = page.getByRole('button', { name: 'Следующий ход' });
  await expect(start).toBeEnabled({ timeout: 20_000 });
  await start.click();
  await expect(page.getByText('Ожидается ответ PO')).toBeVisible();

  const employee = await context.newPage();
  await employee.goto(url ?? '');
  await expect(employee.getByRole('heading', { name: 'Учебный аккаунт PolyMAS' })).toBeVisible();
  await employee.getByLabel('Учебный логин').fill('demo.participant');
  await employee.getByLabel('Учебный код входа').fill('wrong-demo-code');
  const [rejectedLogin] = await Promise.all([
    employee.waitForResponse((response) => response.url().endsWith('/demo/sign-in')),
    employee.getByRole('button', { name: 'Войти в учебный аккаунт' }).click(),
  ]);
  expect(rejectedLogin.status()).toBe(401);
  await expect(employee.getByRole('alert')).toHaveText('Проверьте учебный логин и код.');
  expect((await context.request.get(endpoint)).status()).toBe(401);
  await employee.getByLabel('Учебный логин').fill('demo.participant');
  await employee.getByLabel('Учебный код входа').fill(code ?? '');
  await employee.getByRole('button', { name: 'Войти в учебный аккаунт' }).click();
  await expect(employee.getByText('Мария Озерова · PO · Lead · Разработка · Продукт', { exact: true })).toBeVisible();
  await employee.getByLabel('Текст').fill('Цель пилота и критерии согласованы сотрудником.');
  await employee.getByRole('button', { name: 'Передать результат' }).click();
  await expect(page.getByText('Цель пилота и критерии согласованы сотрудником.')).toBeVisible();
  await expect(page.getByText('Ожидается ответ PO')).toHaveCount(0);
  const own = await (await context.request.get(endpoint)).json();
  expect(own.records.every((record: { channel: string }) => record.channel === 'product')).toBe(true);
  expect(own.records.some((record: { actor: string; source: string }) =>
    record.actor === 'Мария Озерова' && record.source === 'human')).toBe(true);
  const denied = await context.request.post(endpoint, {
    headers: { origin: 'https://unrelated.invalid' },
    data: { revision: own.revision, text: 'Чужой запрос', respond: false },
  });
  expect(denied.status()).toBe(403);
  await employee.screenshot({ path: test.info().outputPath('team-participant.png'), fullPage: true });
});

test('CSV control and intervention finish with separate measured outcomes', async ({ page }) => {
  const token = process.env.POLYMAS_STUDY_E2E_TOKEN;
  test.skip(!token, 'Requires the isolated daemon fixture');
  await page.setViewportSize({ width: 1440, height: 1100 });
  await page.goto('/#connect=' + encodeURIComponent(token ?? ''));
  await page.getByRole('button', { name: 'Сценарии команды', exact: true }).click();
  await page.getByRole('combobox', { name: 'Шаблон кейса' }).selectOption('csv');
  await page.getByRole('button', { name: 'Создать прогон', exact: true }).click();
  const start = page.getByRole('button', { name: 'Запустить моделирование' });
  await expect(start).toBeEnabled();
  await start.click();
  const proposal = page.getByRole('button', { name: 'Применить в прогоне' });
  await expect(proposal).toBeEnabled({ timeout: 30_000 });
  await expect(page.getByText('WARNING PSY-VOICE-01', { exact: true })).toBeVisible();
  await expect(page.getByText('WARNING PSY-ROLE-01', { exact: true })).toBeVisible();
  await expect(page.getByText('Developer 1 недоступен', { exact: false })).toBeVisible();

  await page.getByLabel('Что проверить').fill('Проверьте риск раскрытия обращений чужого аккаунта.');
  await page.getByRole('button', { name: 'Попросить проверку' }).click();
  await expect(page.getByText('Независимая проверка E', { exact: false })).toBeVisible();
  await proposal.click();
  await expect(page.getByRole('heading', { name: 'Пилот', exact: true })).toBeVisible();
  await start.click();
  const report = page.getByRole('heading', { name: 'Итоговый отчёт' });
  await expect(report).toBeVisible({ timeout: 30_000 });
  await expect(page.getByText('Синтетический пример OWN_ACCOUNT.', { exact: false })).toBeVisible();
  await page.getByRole('button', { name: 'Создать парный прогон' }).click();
  await expect(start).toBeEnabled();
  await start.click();
  await expect(report).toBeVisible({ timeout: 30_000 });
  const comparison = page.getByRole('table', { name: 'Сравнение прогонов' });
  const treated = comparison.getByRole('row').filter({ hasText: 'B · Управляемый прогон' });
  const control = comparison.getByRole('row').filter({ hasText: 'A · Штатное согласование' });
  await expect(treated.getByRole('cell', { name: '3 / 3', exact: true })).toHaveCount(2);
  await expect(control.getByRole('cell', { name: '1 / 3', exact: true })).toHaveCount(2);
  await page.screenshot({ path: test.info().outputPath('team-csv-comparison.png'), fullPage: true });
});

test('CSV gives the temporary collaboration a working chat and closes it at the end', async ({ page }) => {
  const token = process.env.POLYMAS_STUDY_E2E_TOKEN;
  test.skip(!token, 'Requires the isolated daemon fixture');
  await page.goto('/#connect=' + encodeURIComponent(token ?? ''));
  await page.getByRole('button', { name: 'Сценарии команды', exact: true }).click();
  await page.getByRole('combobox', { name: 'Шаблон кейса' }).selectOption('csv');
  await page.getByRole('combobox', { name: 'Сотрудничество' }).selectOption('flash');
  await page.getByRole('combobox', { name: 'Режим прогона' }).selectOption('baseline');
  await page.getByRole('button', { name: 'Создать прогон', exact: true }).click();
  const start = page.getByRole('button', { name: 'Запустить моделирование' });
  await expect(start).toBeEnabled();
  await start.click();
  await expect(page.getByRole('heading', { name: 'Итоговый отчёт' })).toBeVisible({ timeout: 30_000 });
  const archived = page.getByRole('region', { name: 'Временная группа · завершена' });
  await expect(archived.getByRole('listitem').first()).toBeVisible();
  await page.screenshot({ path: test.info().outputPath('team-csv-temporary-group.png'), fullPage: true });
});

test('portrait editor keeps free-form data per agent instance after reload', async ({ page, request }) => {
  const token = process.env.POLYMAS_STUDY_E2E_TOKEN;
  test.skip(!token, 'Requires the isolated daemon fixture');
  const headers = { Authorization: 'Bearer ' + token };
  const existing = await (await request.get('/api/state', { headers })).json();
  const configure = async (revision: number, command: object) => {
    const response = await request.post('/api/configure', { headers, data: { revision, command } });
    expect(response.ok(), await response.text()).toBe(true);
    return response.json();
  };
  const role = await configure(existing.config.revision, {
    type: 'create_role', draft: { name: 'Портрет QA', instruction: 'Проверяйте критерии.' },
  });
  await configure(role.revision, {
    type: 'create_agents',
    key: 'study-browser-portraits',
    request: { roleId: role.result.id, roleVersion: 1, count: 2, namePattern: 'Портрет QA {n}' },
  });

  await page.goto('/#connect=' + encodeURIComponent(token ?? ''));
  await page.getByRole('navigation', { name: 'Основная навигация' })
    .getByRole('button', { name: /^Агенты(?:\s|$)/ }).click();
  await page.getByRole('button', { name: /^Экземпляры / }).click();
  await page.getByRole('button', { name: 'Портрет Портрет QA 1', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Портрет агента' });
  await expect(dialog.locator('textarea')).toHaveCount(46);
  await dialog.getByLabel('Возраст', { exact: true }).fill('Около 30 лет');
  const note = 'Спрашивает "почему?"\nСохраняет обратную связь';
  await dialog.getByLabel('Дополнительное описание', { exact: true }).fill(note);
  await expect(dialog.getByRole('region', { name: 'Предпросмотр инструкции' })).toContainText('Около 30 лет');
  await page.screenshot({ path: test.info().outputPath('team-portrait.png'), fullPage: true });
  await dialog.getByRole('button', { name: 'Сохранить портрет' }).click();
  await expect(dialog).toHaveCount(0);
  await page.getByRole('button', { name: 'Портрет Портрет QA 2', exact: true }).click();
  await expect(dialog.getByLabel('Дополнительное описание', { exact: true })).toHaveValue('');
  await dialog.getByRole('button', { name: 'Закрыть', exact: true }).click();
  await expect(dialog).toHaveCount(0);
  await page.reload();
  await page.getByRole('navigation', { name: 'Основная навигация' })
    .getByRole('button', { name: /^Агенты(?:\s|$)/ }).click();
  await page.getByRole('button', { name: /^Экземпляры / }).click();
  await page.getByRole('button', { name: 'Портрет Портрет QA 1', exact: true }).click();
  await expect(dialog.getByRole('heading', { name: 'Портрет агента · Портрет QA 1' })).toBeVisible();
  await expect(dialog.getByLabel('Дополнительное описание', { exact: true })).toHaveValue(note);
});
