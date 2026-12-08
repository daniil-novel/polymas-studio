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

test('a participant supplies a result through the scoped browser page', async ({ context, page, request }) => {
  const token = process.env.POLYMAS_STUDY_E2E_TOKEN;
  const relayKey = process.env.POLYMAS_PARTICIPANT_RELAY_KEY;
  test.skip(!token || !relayKey, 'Requires the isolated browser workflow relay fixture');
  await page.goto('/#connect=' + encodeURIComponent(token ?? ''));
  await page.getByRole('button', { name: 'Сценарии команды', exact: true }).click();
  await page.getByRole('combobox', { name: 'Режим прогона', exact: true }).selectOption('hybrid');
  await page.getByRole('button', { name: 'Создать прогон', exact: true }).click();
  await page.getByText('Рабочие аккаунты участников').click();
  await page.getByLabel('Место в команде').selectOption('po');
  await page.getByLabel('Идентификатор OIDC (sub)').fill('study-browser-employee');
  await page.getByLabel('Грейд').fill('Lead');
  await page.getByRole('button', { name: 'Назначить сотрудника' }).click();
  const url = await page.getByRole('link', { name: 'Ссылка для участника' }).getAttribute('href');
  expect(url).toBeTruthy();

  const start = page.getByRole('button', { name: 'Следующий ход' });
  await expect(start).toBeEnabled({ timeout: 20_000 });
  await start.click();
  await expect(page.getByText('Ожидается ответ PO')).toBeVisible();

  await context.route('https://study.invalid/**', async (route) => {
    const incoming = route.request();
    const target = new URL(incoming.url());
    const response = await request.fetch('http://127.0.0.1:8787' + target.pathname, {
      method: incoming.method(),
      headers: {
        'x-polymas-relay': relayKey ?? '',
        'x-polymas-subject': 'study-browser-employee',
        origin: 'https://study.invalid',
        ...(incoming.method() === 'POST' ? { 'content-type': 'application/json' } : {}),
      },
      data: incoming.postData() ?? undefined,
    });
    await route.fulfill({ response });
  });
  const employee = await context.newPage();
  await employee.goto(url ?? '');
  await expect(employee.getByText('PO · PO · Lead · Разработка · Продукт', { exact: true })).toBeVisible();
  await employee.getByLabel('Текст').fill('Цель пилота и критерии согласованы сотрудником.');
  await employee.getByRole('button', { name: 'Передать результат' }).click();
  await expect(page.getByText('Цель пилота и критерии согласованы сотрудником.')).toBeVisible();
  await expect(page.getByText('Ожидается ответ PO')).toHaveCount(0);
  await employee.screenshot({ path: test.info().outputPath('team-participant.png'), fullPage: true });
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
