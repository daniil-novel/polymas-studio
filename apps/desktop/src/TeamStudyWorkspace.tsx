import { useEffect, useRef, useState } from 'react';
import type { ApiClient } from './api';
import type { Stored } from './types';
import './team-study.css';

type Mode = 'baseline' | 'intervention' | 'hybrid';
interface CaseStudy { title: string; source: string; brief: string }
interface Summary { id: string; name: string; mode: Mode; completed: boolean; step: number }
interface Event {
  id: number;
  at: string;
  channel: string;
  actor: string;
  source: 'agent' | 'observer' | 'human' | 'system';
  kind: string;
  text: string;
  related: number | null;
  criterion: string;
}
interface Warning {
  code: string;
  title: string;
  theory: string;
  action: string;
  evidence: number[];
}
interface Study {
  id: string;
  case: CaseStudy;
  mode: Mode;
  members: { id: string; name: string; channel: string; role: string; grade: string; source: string }[];
  channels: Record<string, string>;
  records: Event[];
  warnings: Warning[];
  step: number;
  paused: boolean;
  transferred: boolean;
  completed: boolean;
  report: string | null;
  observerStatus: string;
  waitingFor?: string | null;
}
interface Overview { case: CaseStudy; runs: Summary[]; participantEnabled: boolean }
const modes: Record<Mode, string> = {
  baseline: 'A · Штатное согласование',
  intervention: 'B · Управляемый прогон',
  hybrid: 'Гибридный прогон',
};
const sources = { agent: 'ИИ-агент', observer: 'Наблюдатель', human: 'Человек', system: 'Studio' };
const path = '/api/team-studies';

export function TeamStudyWorkspace({ client, ready }: { client: ApiClient; ready: boolean }) {
  const [runs, setRuns] = useState<Summary[]>([]);
  const [draft, setDraft] = useState<CaseStudy | null>(null);
  const [mode, setMode] = useState<Mode>('intervention');
  const [current, setCurrent] = useState<Stored<Study> | null>(null);
  const [compare, setCompare] = useState<Study | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [automatic, setAutomatic] = useState(false);
  const [reason, setReason] = useState('');
  const [participantEnabled, setParticipantEnabled] = useState(false);
  const [memberId, setMemberId] = useState('d4');
  const [subject, setSubject] = useState('');
  const [grade, setGrade] = useState('Middle');
  const [participantUrl, setParticipantUrl] = useState('');
  const [eventId, setEventId] = useState<number | null>(null);
  const stop = useRef(false);
  const study = current?.value;

  useEffect(() => {
    const controller = new AbortController();
    client.request<Overview>(path, undefined, controller.signal).then((value) => {
      if (controller.signal.aborted) return;
      setDraft(value.case);
      setRuns(value.runs);
      setParticipantEnabled(value.participantEnabled);
    }).catch((failure: unknown) => {
      if (!controller.signal.aborted) {
        setError(failure instanceof Error ? failure.message : 'Список прогонов недоступен');
      }
    });
    return () => { controller.abort(); stop.current = true; };
  }, [client]);

  const hybridId = study?.mode === 'hybrid' ? study.id : undefined;
  useEffect(() => {
    if (!hybridId || busy) return;
    const controller = new AbortController();
    const timer = window.setInterval(() => {
      client.request<Stored<Study>>(path + '/' + hybridId, undefined, controller.signal)
        .then((result) => {
          if (!controller.signal.aborted) {
            setCurrent((previous) => previous?.value.id === hybridId && previous.revision < result.revision
              ? result : previous);
          }
        })
        .catch(() => { /* Keep the last consistent snapshot until the next poll. */ });
    }, 1400);
    return () => { controller.abort(); window.clearInterval(timer); };
  }, [busy, client, hybridId]);

  async function action(run: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    setError('');
    try {
      await run();
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : 'Действие не выполнено');
    } finally {
      setBusy(false);
    }
  }

  async function refreshList() {
    setRuns((await client.request<Overview>(path)).runs);
  }

  async function select(id: string) {
    await action(async () => {
      setCurrent(await client.request<Stored<Study>>(path + '/' + encodeURIComponent(id)));
      setCompare(null);
      setParticipantUrl('');
      setEventId(null);
    });
  }

  async function create(copy?: Study) {
    if (!copy && !draft) return;
    await action(async () => {
      const next = await client.request<Stored<Study>>(path, {
        case: copy?.case ?? draft,
        mode: copy ? (copy.mode === 'baseline' ? 'intervention' : 'baseline') : mode,
        copyFrom: copy?.id,
      });
      setCurrent(next);
      setCompare(copy ?? null);
      setParticipantUrl('');
      setEventId(null);
      await refreshList();
    });
  }

  async function advance(runAll: boolean) {
    if (!current || !ready || current.value.paused || current.value.completed || current.value.waitingFor) return;
    stop.current = false;
    await action(async () => {
      let next = current;
      setAutomatic(runAll);
      try {
        do {
          const previous = next.value.step;
          next = await client.request<Stored<Study>>(path + '/' + next.value.id + '/next', {
            revision: next.revision,
          });
          setCurrent(next);
          if (next.value.step === previous) break;
        } while (runAll && !stop.current && !next.value.completed && !next.value.paused);
        await refreshList();
      } finally {
        setAutomatic(false);
      }
    });
  }

  async function bindParticipant(remove = false) {
    if (!current || !study) return;
    await action(async () => {
      const result = await client.request<Stored<Study> & { url: string }>(
        path + '/' + study.id + '/participants',
        { revision: current.revision, memberId, subject: remove ? null : subject.trim(), grade },
      );
      setCurrent(result);
      setSubject('');
      setParticipantUrl(result.url);
    });
  }

  async function decide(apply: boolean) {
    if (!current || !study) return;
    await action(async () => {
      setCurrent(await client.request<Stored<Study>>(path + '/' + study.id + '/decision', {
        revision: current.revision, apply, reason,
      }));
      setReason('');
    });
  }

  async function download(format: string) {
    if (!study) return;
    await action(async () => {
      const file = await client.request<{ name: string; text?: string; bytes?: number[] }>(
        path + '/' + study.id + '/export/' + format,
      );
      const blob = new Blob([file.bytes ? new Uint8Array(file.bytes) : (file.text ?? '')], {
        type: file.bytes ? 'application/pdf' : 'text/plain;charset=utf-8',
      });
      const url = URL.createObjectURL(blob);
      const link = document.createElement('a');
      link.href = url;
      link.download = file.name;
      link.click();
      window.setTimeout(() => URL.revokeObjectURL(url), 15_000);
    });
  }

  function showEvidence(id: number) {
    setEventId(id);
    document.getElementById('study-event-' + id)?.scrollIntoView({ block: 'nearest' });
  }

  return (
    <section className="study-workspace" aria-label="Сценарии команды">
      {error && <p role="alert" className="warning">{error}</p>}
      <div className="study-setup">
        <details open={!study}>
          <summary>Кейс и параметры запуска</summary>
          {draft && <form onSubmit={(event) => { event.preventDefault(); void create(); }}>
            <label>Название кейса<input value={draft.title}
              onChange={(event) => setDraft({ ...draft, title: event.target.value })} /></label>
            <label>Источник<input type="url" value={draft.source}
              onChange={(event) => setDraft({ ...draft, source: event.target.value })} /></label>
            <label>Условия<textarea rows={3} value={draft.brief}
              onChange={(event) => setDraft({ ...draft, brief: event.target.value })} /></label>
            <label>Формат<select value={mode} onChange={(event) => setMode(event.target.value as Mode)}>
              {Object.entries(modes).map(([id, label]) => <option value={id} key={id}>{label}</option>)}
            </select></label>
            <button type="submit" className="primary" disabled={busy}>Создать прогон</button>
          </form>}
        </details>
        <label>Сохранённые прогоны
          <select value={study?.id ?? ''} disabled={busy} onChange={(event) => void select(event.target.value)}>
            <option value="" disabled>Выберите прогон</option>
            {runs.map((run) => <option key={run.id} value={run.id}>{run.name} · {modes[run.mode]} · {run.step}</option>)}
          </select>
        </label>
      </div>
      {study && <>
        <header className="study-toolbar">
          <div>
            <h2>{study.case.title}</h2>
            <a href={study.case.source} target="_blank" rel="noreferrer">Источник кейса</a>
            <p>{modes[study.mode]} · {study.members.length} участников · {study.completed ? 'Завершён' : 'Ход ' + study.step}</p>
          </div>
          <div className="study-actions">
            <button className="primary" disabled={!ready || busy || study.paused || study.completed || !!study.waitingFor}
              onClick={() => void advance(true)}>Запустить моделирование</button>
            <button disabled={!ready || busy || study.paused || study.completed || !!study.waitingFor}
              onClick={() => void advance(false)}>Следующий ход</button>
            {automatic && <button onClick={() => { stop.current = true; }}>Остановить после хода</button>}
            <button disabled={busy} onClick={() => void create(study)}>Создать парный прогон</button>
          </div>
        </header>
        <p role="status">{busy ? 'Выполняется запрос…' : study.observerStatus}</p>
        {!ready && <p className="muted">Для нового хода подключите Codex в настройках исполнителя.</p>}
        {compare && <table className="study-comparison">
          <caption>Сравнение прогонов</caption>
          <thead><tr><th>Режим</th><th>Записей</th><th>Предупреждений</th><th>Перевод</th></tr></thead>
          <tbody>{[compare, study].map((run) => <tr key={run.id}>
            <td>{modes[run.mode]}</td><td>{run.records.length}</td><td>{run.warnings.length}</td>
            <td>{run.transferred ? 'Применён' : 'Обычный состав'}</td>
          </tr>)}</tbody>
        </table>}
        {study.mode === 'hybrid' && <details className="study-participants">
          <summary>Рабочие аккаунты участников</summary>
          {participantEnabled ? <form onSubmit={(event) => {
            event.preventDefault();
            void bindParticipant();
          }}>
            <label>Место в команде<select value={memberId} onChange={(event) => setMemberId(event.target.value)}>
              {study.members.map((member) => <option key={member.id} value={member.id}>
                {member.name} · {member.grade}{member.source === 'human' ? ' · Человек' : ''}
              </option>)}
            </select></label>
            <label>Идентификатор OIDC (sub)<input value={subject} onChange={(event) => setSubject(event.target.value)}
              autoComplete="off" maxLength={255} required /></label>
            <label>Грейд<input value={grade} onChange={(event) => setGrade(event.target.value)} maxLength={80} required /></label>
            <div className="study-actions">
              <button type="submit" disabled={busy || study.completed || !subject.trim()}>Назначить сотрудника</button>
              <button type="button" disabled={busy || study.completed || study.members
                .find((member) => member.id === memberId)?.source !== 'human'}
                onClick={() => void bindParticipant(true)}>Отозвать доступ</button>
            </div>
            {participantUrl && <a href={participantUrl} target="_blank" rel="noreferrer">Ссылка для участника</a>}
          </form> : <p>Настройте корпоративный OIDC-шлюз, чтобы приглашать людей.</p>}
        </details>}
        {study.waitingFor && <p role="status">Ожидается ответ {study.members.find((member) => member.id === study.waitingFor)?.name}</p>}
        <div className="study-monitor">
          <div className="study-channels">
            {Object.entries(study.channels).map(([channel, title]) => (
              <section key={channel} aria-label={title} className="study-chat">
                <header><h3>{title}</h3>
                  <p>{study.members.filter((member) => member.channel === channel)
                    .map((member) => member.name + (member.grade === 'Lead' ? ' · Lead' : '')).join(', ')}</p>
                </header>
                <ol aria-label={'Сообщения · ' + title}>
                  {study.records.filter((row) => row.channel === channel).map((row) => (
                    <li key={row.id} id={'study-event-' + row.id} className={eventId === row.id ? 'selected' : ''}>
                      <div><strong>{row.actor}</strong><span>{sources[row.source]} · E{row.id}</span></div>
                      <p>{row.text}</p>
                      {!!row.criterion && <small>{row.criterion}</small>}
                    </li>
                  ))}
                </ol>
              </section>
            ))}
          </div>
          <aside className="study-observer" aria-label="Предупреждения наблюдателя">
            <h3>Наблюдатель</h3>
            {study.warnings.map((warning) => (
              <article className="study-warning" key={warning.code + warning.evidence.join('-')}>
                <strong>WARNING {warning.code}</strong>
                <h4>{warning.title}</h4>
                <p>{warning.action}</p>
                <details><summary>Психологическая практика</summary><p>{warning.theory}</p></details>
                <div className="study-actions">
                  {warning.evidence.map((id) => <button key={id} onClick={() => showEvidence(id)}>E{id}</button>)}
                </div>
              </article>
            ))}
            {study.paused && <div className="study-decision">
              <h4>Новый состав пилота</h4>
              <p>Developer 4 → группа «Пилот» · ведущий Developer 6 · проверка QA Auto 1</p>
              <button className="primary" disabled={busy} onClick={() => void decide(true)}>Применить в прогоне</button>
              <label>Причина продолжения штатно<textarea rows={2} value={reason}
                onChange={(event) => setReason(event.target.value)} /></label>
              <button disabled={busy || !reason.trim()} onClick={() => void decide(false)}>Отклонить с причиной</button>
            </div>}
          </aside>
        </div>
        <footer className="study-actions" aria-label="Экспорт прогона">
          <button disabled={busy} onClick={() => void download('log')}>Скачать .log</button>
          <button disabled={busy} onClick={() => void download('txt')}>Скачать .txt</button>
          <button disabled={busy || !study.completed} onClick={() => void download('pdf')}>Скачать PDF</button>
        </footer>
        {study.report && <section className="study-report"><h3>Итоговый отчёт</h3><p>{study.report}</p></section>}
      </>}
    </section>
  );
}
