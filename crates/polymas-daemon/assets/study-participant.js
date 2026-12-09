/* global document, fetch, FormData, location, setInterval */
'use strict';
const byId = (id) => document.getElementById(id);
const path = '/api/study-participant/' + encodeURIComponent(location.pathname.split('/').at(-1));
const form = document.querySelector('form');
const status = byId('status');
let revision;
let sending = false;
let refreshing = false;
async function refresh() {
  if (sending || refreshing) return;
  refreshing = true;
  try {
    const response = await fetch(path);
    if (!response.ok) throw new Error('Войдите под аккаунтом, которому назначено место в прогоне.');
    const data = await response.json();
    revision = data.revision;
    byId('member').textContent = [data.member.name, data.member.role, data.member.grade, data.member.team].join(' · ');
    byId('case').textContent = data.case.title + '\n' + data.case.brief;
    byId('task').textContent = data.waiting?.topic ?? 'Ожидание нового задания';
    byId('review').hidden = !['rejected', 'approved', 'qa_confirmed', 'risk_handled', 'pilot_passed'].includes(data.waiting?.mode);
    byId('csv-choices').hidden = !data.waiting?.csvDecision;
    byId('submit-task').hidden = !data.waiting;
    byId('export').href = path + '/export';
    byId('export').hidden = false;
    status.textContent = data.completed ? 'Прогон завершён' : '';
    form.hidden = data.completed;
    byId('messages').replaceChildren(...data.records.map((record) => {
      const row = document.createElement('li');
      const labels = { agent: 'ИИ-агент', human: 'Человек', observer: 'Наблюдатель', system: 'Studio' };
      row.textContent = 'E' + record.id + ' · ' + record.actor + ' · ' + labels[record.source] + '\n' + record.text;
      return row;
    }));
  } catch (error) {
    status.textContent = error.message;
    form.hidden = true;
    byId('messages').replaceChildren();
    byId('export').hidden = true;
    for (const id of ['task', 'member', 'case']) byId(id).textContent = '';
  } finally {
    refreshing = false;
  }
}
form.addEventListener('submit', async (event) => {
  event.preventDefault();
  if (sending) return;
  sending = true;
  try {
    const data = new FormData(form);
    const response = await fetch(path, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        revision, text: data.get('text'), respond: event.submitter?.value === 'respond',
        confirmed: data.get('confirm') === 'on', criterion: data.get('criterion'),
        requirements: byId('csv-choices').hidden ? [] : data.getAll('requirement'),
      }),
    });
    if (!response.ok) throw new Error('Сообщение не отправлено. Проверьте актуальную версию чата.');
    form.reset();
    sending = false;
    await refresh();
  } catch (error) {
    status.textContent = error.message;
  } finally {
    sending = false;
  }
});
void refresh();
setInterval(() => { void refresh(); }, 1800);
