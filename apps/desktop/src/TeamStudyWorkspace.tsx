import { useEffect, useMemo, useRef, useState } from 'react';
import type { ApiClient } from './api';
import type { Stored } from './types';
import { StudyMemberEditor, type MemberPatch, type StudyMember } from './StudyMemberEditor';
import { GraphView } from './graph/GraphView';
import type { GraphProjection } from './graph/model';
import './team-study.css';

type Collaboration = 'hierarchy' | 'flash' | 'independent';
type Phase = 'forming' | 'storming' | 'norming' | 'performing' | 'adjourning';
interface Settings {
  collaboration: Collaboration;
  target: string;
  deadline: string;
  acceptance: string;
  facts: string;
  assumptions: string;
  culture: string;
  support: string;
}
const formats: Record<Collaboration, string> = {
  hierarchy: 'Иерархия', flash: 'Временная группа', independent: 'Независимые варианты',
};
const phases: Record<Phase, string> = {
  forming: 'Сбор', storming: 'Обсуждение', norming: 'Согласование',
  performing: 'Работа', adjourning: 'Завершение',
};
const editableSettings: { id: Exclude<keyof Settings, 'collaboration'>; label: string }[] = [
  { id: 'target', label: 'Цель и результат' }, { id: 'deadline', label: 'Срок' },
  { id: 'acceptance', label: 'Критерии приёмки' }, { id: 'facts', label: 'Факты и источники' },
  { id: 'assumptions', label: 'Учебные допущения' }, { id: 'culture', label: 'Ценности и ритуалы команды' },
  { id: 'support', label: 'Выбор подзадач и поддержка' },
];
type Mode = 'baseline' | 'intervention' | 'hybrid';
type CaseKind = 'cloudflare' | 'csv';
interface CaseStudy { kind?: CaseKind; title: string; source: string; brief: string }
interface CasePreset { case: CaseStudy; settings: Settings }
interface PilotPlan {
  lead: string;
  engineer: string;
  analyst: string;
  qa: string;
  reason: string;
  evidence: number[];
  requiredSkills: string[];
}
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
  members: StudyMember[];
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
  settings: Settings;
  phase: Phase;
  contextVersion: number;
  pairId?: string | null;
  pilot?: PilotPlan | null;
  recommendation?: PilotPlan | null;
  reviewPending?: boolean;
  pendingCheck?: number | null;
  csvRequirements?: string[];
}
interface Overview {
  case: CaseStudy;
  runs: Summary[];
  participantEnabled: boolean;
  demoExecutor?: boolean;
  settings: Settings;
  teamRoles: string[];
  presets: Record<CaseKind, CasePreset>;
}
const modes: Record<Mode, string> = {
  baseline: 'A · Штатное согласование',
  intervention: 'B · Управляемый прогон',
  hybrid: 'Гибридный прогон',
};
const theorySources: Record<string, string> = {
  'PSY-LEAD-01': 'https://doi.org/10.1016/j.leaqua.2011.07.014',
  'PSY-VOICE-01': 'https://doi.org/10.1016/j.infsof.2023.107267',
  'PSY-CONTEXT-01': 'https://pubmed.ncbi.nlm.nih.gov/10783543/',
  'PSY-GOAL-01': 'https://pubmed.ncbi.nlm.nih.gov/12237980/',
  'PSY-ROLE-01': 'https://doi.org/10.1111/j.1467-6486.2007.00666.x',
  'PSY-DECISION-01': 'https://doi.org/10.1037/0022-3514.48.6.1467',
};
const sources = { agent: 'ИИ-агент', observer: 'Наблюдатель', human: 'Человек', system: 'Studio' };
const path = '/api/team-studies';
const pins = {};

function participantLabel(member: StudyMember) {
  return member.participantName || member.portrait.fields.displayName || member.name;
}

function membership(study: Study, id: string) {
  const seat = study.members.find((member) => member.id === id);
  return seat ? participantLabel(seat) + (participantLabel(seat) === seat.name ? '' : ' · ' + seat.name) : id;
}

function resolutionTime(records: Event[]) {
  const resolved = records.find((row) => row.kind === 'risk_handled');
  const risk = records.find((row) => row.id === resolved?.related && row.kind === 'risk');
  if (!risk || !resolved) return '—';
  return Math.max(0, Math.round((Date.parse(resolved.at) - Date.parse(risk.at)) / 1000)) + ' с';
}

function measure(study: Study) {
  const decisions = study.records.filter((row) => row.kind === 'approved' || row.kind === 'rejected');
  return {
    decisions: decisions.length,
    reasoned: decisions.filter((row) => row.criterion.trim()).length,
    checks: study.records.filter((row) => row.kind === 'pilot_passed').length,
    requirements: study.case.kind === 'csv' ? (study.csvRequirements?.length ?? 0) + ' / 3' : '—',
    riskTime: resolutionTime(study.records),
  };
}

function teachingMoment(row: Event | undefined) {
  if (!row) return null;
  if (row.source === 'human') return { title: 'Человек в цифровой команде', action: 'Сотрудник внёс вклад из назначенной организационной роли.' };
  if (row.kind === 'brief') return { title: 'Постановка целей · Локк', action: 'В карточке зафиксированы результат, срок и критерии приёмки.' };
  if (row.kind === 'checkpoint') return { title: 'Групповая динамика · Такмен', action: 'На контрольной точке команда сверяет решения и возражения.' };
  if (row.kind === 'role_filled') return { title: 'Командная роль и навык · Белбин', action: 'Состав обновлён по требованиям задачи и доступности участников.' };
  if (row.kind === 'context_acknowledged') return { title: 'Общая ментальная модель', action: 'Исполнитель подтвердил действующую версию задания.' };
  if (row.kind === 'risk_handled') return { title: 'Психологическая безопасность · Эдмондсон', action: 'QA вернулся к блокирующему возражению и зафиксировал результат.' };
  if (row.kind === 'risk') return { title: 'Психологическая безопасность · Эдмондсон', action: 'Риск сформулирован отдельным сообщением перед согласованием.' };
  if (row.kind === 'independent_draft') return { title: 'Якорение', action: 'Оценка зафиксирована без получения черновика коллеги.' };
  if (row.kind === 'fact') return { title: 'Распределённые факты · Стассер и Тайтус', action: 'Факт из чата стал доступен следующим исполнителям.' };
  if (row.kind === 'intervention' && row.channel === 'pilot') return { title: 'Амбидекстрическое лидерство · Розинг', action: 'У пилота появился руководитель и обновилась версия переданного контекста.' };
  if (row.kind === 'pilot_passed') return { title: 'Внедрение инноваций', action: 'QA зафиксировал результат по одному из критериев пилота.' };
  return null;
}

function topology(study: Study | undefined): GraphProjection {
  if (!study) return { nodes: [], edges: [], impulses: [] };
  const last = study.records.at(-1);
  const leadershipWarning = study.warnings.some((warning) => warning.code === 'PSY-LEAD-01');
  return {
    nodes: study.members.map((member) => ({
      id: member.id,
      label: participantLabel(member),
      kind: 'agent' as const,
      group: member.channel,
      state: member.id === 'lead' && leadershipWarning ? 'failed' : study.waitingFor === member.id
        ? 'waiting_user' : 'idle',
      active: !study.completed && last?.actor === member.name,
      coordinator: member.grade === 'Lead',
    })),
    edges: study.members.filter((member) => member.id !== 'po' && member.id !== 'lead')
      .map((member) => ({
        id: 'reports-' + member.id,
        from: member.channel === 'pilot' && member.id !== (study.pilot?.lead ?? 'd6')
          ? (study.pilot?.lead ?? 'd6') : 'lead',
        to: member.id,
      }))
      .concat({ id: 'decision-path', from: 'po', to: 'lead' }),
    impulses: [],
  };
}

export function TeamStudyWorkspace({ client, ready }: { client: ApiClient; ready: boolean }) {
  const [runs, setRuns] = useState<Summary[]>([]);
  const [draft, setDraft] = useState<CaseStudy | null>(null);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [presets, setPresets] = useState<Overview['presets'] | null>(null);
  const [demoNotes, setDemoNotes] = useState(false);
  const [visibleMoment, setVisibleMoment] = useState<number | null>(null);
  const [graphOpen, setGraphOpen] = useState(false);
  const [editMember, setEditMember] = useState<StudyMember | null>(null);
  const [teamRoles, setTeamRoles] = useState<string[]>([]);
  const [selectedMember, setSelectedMember] = useState<string | null>(null);
  const [mode, setMode] = useState<Mode>('intervention');
  const [current, setCurrent] = useState<Stored<Study> | null>(null);
  const [compare, setCompare] = useState<Study | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [automatic, setAutomatic] = useState(false);
  const [reason, setReason] = useState('');
  const [checkText, setCheckText] = useState('');
  const [demoExecutor, setDemoExecutor] = useState(false);
  const [participantEnabled, setParticipantEnabled] = useState(false);
  const [memberId, setMemberId] = useState('d4');
  const [subject, setSubject] = useState('');
  const [grade, setGrade] = useState('Middle');
  const [participantName, setParticipantName] = useState('');
  const [participantUrl, setParticipantUrl] = useState('');
  const [eventId, setEventId] = useState<number | null>(null);
  const stop = useRef(false);
  const study = current?.value;
  const graph = useMemo(() => topology(study), [study]);
  const lastEvent = study?.records.at(-1);
  const moment = teachingMoment(lastEvent);

  useEffect(() => {
    if (!demoNotes || !lastEvent) return;
    const show = window.setTimeout(() => setVisibleMoment(lastEvent.id), 0);
    const hide = window.setTimeout(() => setVisibleMoment(null), 6500);
    return () => { window.clearTimeout(show); window.clearTimeout(hide); };
  }, [demoNotes, lastEvent]);

  useEffect(() => {
    const controller = new AbortController();
    client.request<Overview>(path, undefined, controller.signal).then((value) => {
      if (controller.signal.aborted) return;
      setDraft(value.case);
      setSettings(value.settings);
      setPresets(value.presets);
      setTeamRoles(value.teamRoles);
      setRuns(value.runs);
      setParticipantEnabled(value.participantEnabled);
      setDemoExecutor(!!value.demoExecutor);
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
      const selected = await client.request<Stored<Study>>(path + '/' + encodeURIComponent(id));
      setCurrent(selected);
      setCompare(selected.value.pairId ? (await client.request<Stored<Study>>(
        path + '/' + encodeURIComponent(selected.value.pairId),
      )).value : null);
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
        settings,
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
          const observing = next.value.reviewPending;
          next = await client.request<Stored<Study>>(path + '/' + next.value.id + '/next', {
            revision: next.revision,
          });
          setCurrent(next);
          if (next.value.step === previous
            && (!observing || next.value.reviewPending || next.value.waitingFor)) break;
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
        { revision: current.revision, memberId, subject: remove ? null : subject.trim(),
          grade, displayName: participantName.trim() || undefined },
      );
      setCurrent(result);
      setSubject('');
      setParticipantName('');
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

  async function saveMember(patch: MemberPatch) {
    if (!current || !study) return;
    const updated = await client.request<Stored<Study>>(path + '/' + study.id + '/members', {
      ...patch, revision: current.revision,
    });
    setCurrent(updated);
  }

  async function requestCheck() {
    if (!current || !study) return;
    await action(async () => {
      setCurrent(await client.request<Stored<Study>>(path + '/' + study.id + '/review', {
        revision: current.revision,
        request: study.records.find((row) => row.id === study.pendingCheck)?.text ?? checkText,
      }));
      setCheckText('');
    });
  }

  async function selectDefaultObserver() {
    if (!current || !study) return;
    await action(async () => {
      setCurrent(await client.request<Stored<Study>>(path + '/' + study.id + '/observer-profile', {
        revision: current.revision,
      }));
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
            {presets && <label>Шаблон кейса
              <select aria-label="Шаблон кейса" value={draft.kind ?? 'cloudflare'} onChange={(event) => {
                const preset = presets[event.target.value as CaseKind];
                setDraft(preset.case);
                setSettings(preset.settings);
              }}>
                <option value="cloudflare">Cloudflare · безопасный выпуск</option>
                <option value="csv">Выгрузка обращений в CSV</option>
              </select>
            </label>}
            <label>Название кейса<input value={draft.title}
              onChange={(event) => setDraft({ ...draft, title: event.target.value })} /></label>
            <label>Источник<input type="url" value={draft.source}
              onChange={(event) => setDraft({ ...draft, source: event.target.value })} /></label>
            <label>Условия<textarea rows={3} value={draft.brief}
              onChange={(event) => setDraft({ ...draft, brief: event.target.value })} /></label>
            <label>Режим прогона<select aria-label="Режим прогона" value={mode} onChange={(event) => setMode(event.target.value as Mode)}>
              {Object.entries(modes).map(([id, label]) => <option value={id} key={id}>{label}</option>)}
            </select></label>
            {settings && <>
              <label>Сотрудничество<select value={settings.collaboration}
                onChange={(event) => setSettings({ ...settings, collaboration: event.target.value as Collaboration })}>
                {Object.entries(formats).map(([id, label]) => <option value={id} key={id}>{label}</option>)}
              </select></label>
              <details><summary>Цель, критерии, факты и культура</summary>
                <div className="study-fields">{editableSettings.map(({ id, label }) => (
                  <label key={id}>{label}<textarea value={settings[id]} rows={2} maxLength={1500}
                    required={id !== 'acceptance'}
                    onChange={(event) => setSettings({ ...settings, [id]: event.target.value })} /></label>
                ))}</div>
              </details>
            </>}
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
            {demoExecutor && <p>Учебный симулятор · без подписки Codex</p>}
            <a href={study.case.source} target="_blank" rel="noreferrer">Источник кейса</a>
            <p>{modes[study.mode]} · {study.members.length} участников · {study.completed ? 'Завершён' : 'Ход ' + study.step}</p>
            <p>{formats[study.settings.collaboration]} · {phases[study.phase]} · Контекст v{study.contextVersion}</p>
          </div>
          <div className="study-actions">
            <button className="primary" disabled={!ready || busy || study.paused || study.completed || !!study.waitingFor}
              onClick={() => void advance(true)}>Запустить моделирование</button>
            <button disabled={!ready || busy || study.paused || study.completed || !!study.waitingFor}
              onClick={() => void advance(false)}>Следующий ход</button>
            {automatic && <button onClick={() => { stop.current = true; }}>Остановить после хода</button>}
            <button disabled={busy} onClick={() => void create(study)}>Создать парный прогон</button>
            <label className="study-toggle"><input type="checkbox" checked={demoNotes}
              onChange={(event) => setDemoNotes(event.target.checked)} />Пояснения к демо</label>
          </div>
        </header>
        {demoNotes && moment && lastEvent && visibleMoment === lastEvent.id && (
          <section className="study-theory-callout" aria-label="Пояснение к демо" aria-live="polite">
            <strong>{moment.title}</strong><p>{moment.action}</p>
            <button onClick={() => showEvidence(lastEvent.id)}>E{lastEvent.id}</button>
          </section>
        )}
        <p role="status">{busy ? 'Выполняется запрос…' : study.observerStatus}</p>
        {study.observerStatus.startsWith('OBS-01') && <button disabled={busy} onClick={() => void selectDefaultObserver()}>
          Использовать профиль Codex по умолчанию
        </button>}
        <details className="study-roster">
          <summary>Состав, навыки и портреты</summary>
          <table>
            <thead><tr><th>Участник</th><th>Подкоманда</th><th>Командные роли</th><th>Навыки</th><th>Загрузка</th><th>Портрет</th></tr></thead>
            <tbody>{study.members.map((member) => <tr key={member.id}>
              <th>{participantLabel(member)}<small>{member.name}{member.portrait.fields.age && ' · ' + 'Возраст ' + member.portrait.fields.age}</small></th>
              <td>{study.channels[member.channel]}</td>
              <td>{member.teamRoles.join(', ')}</td><td>{member.skills.join(', ')}</td>
              <td>{member.availability.available ? member.availability.load + ' / ' + member.availability.capacity : 'Недоступен'}</td>
              <td><button type="button" disabled={busy || (study.step !== 0 && !study.paused) || !!study.waitingFor}
                aria-label={'Изменить портрет ' + member.name} onClick={() => setEditMember(member)}>
                v{member.portrait.version} · Изменить
              </button></td>
            </tr>)}</tbody>
          </table>
        </details>
        {editMember && <StudyMemberEditor key={editMember.id} member={editMember} roles={teamRoles}
          profileLocked={study.step !== 0} onClose={() => setEditMember(null)} onSave={saveMember} />}
        <details className="study-graph" open={graphOpen} onToggle={(event) => setGraphOpen(event.currentTarget.open)}>
          <summary>Граф состава и согласования</summary>
          {graphOpen && <div className="study-graph-canvas">
            <GraphView projection={graph} pinned={pins} selectedId={selectedMember}
              onSelect={setSelectedMember} query="" groupLabels={study.channels} scopeKey={study.id} />
          </div>}
          {selectedMember && study.members.filter((member) => member.id === selectedMember).map((member) => (
            <p key={member.id}>{membership(study, member.id)} · {member.grade} · {study.channels[member.channel]}
              {member.teamRoles?.length > 0 && ' · ' + member.teamRoles.join(', ')}</p>
          ))}
        </details>
        {!ready && <p className="muted">Для нового хода подключите Codex в настройках исполнителя.</p>}
        {compare && <table className="study-comparison" aria-label="Сравнение прогонов">
          <caption>Сравнение прогонов</caption>
          <thead><tr><th>Режим</th><th>Решения с критериями</th><th>Проверки пилота</th><th>Учтено условий</th>
            <th>Время до закрытия риска</th><th>Ходы</th><th>Перевод</th></tr></thead>
          <tbody>{[compare, study].map((run) => {
            const metrics = measure(run);
            return <tr key={run.id}>
              <td>{modes[run.mode]}</td><td>{metrics.reasoned} / {metrics.decisions}</td>
              <td>{metrics.checks} / 3</td><td>{metrics.requirements}</td><td>{metrics.riskTime}</td><td>{run.step}</td>
              <td>{run.transferred ? 'Применён' : 'Обычный состав'}</td>
            </tr>;
          })}</tbody>
        </table>}
        {study.mode === 'hybrid' && <details className="study-participants">
          <summary>Рабочие аккаунты участников</summary>
          {participantEnabled ? <form onSubmit={(event) => {
            event.preventDefault();
            void bindParticipant();
          }}>
            <label>Место в команде<select aria-label="Место в команде" value={memberId} onChange={(event) => setMemberId(event.target.value)}>
              {study.members.map((member) => <option key={member.id} value={member.id}>
                {member.name} · {member.grade}{member.source === 'human' ? ' · Человек' : ''}
              </option>)}
            </select></label>
            <label>Идентификатор OIDC (sub)<input value={subject} onChange={(event) => setSubject(event.target.value)}
              autoComplete="off" maxLength={255} required /></label>
            <label>Имя сотрудника<input value={participantName}
              onChange={(event) => setParticipantName(event.target.value)} maxLength={120} /></label>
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
                    .map((member) => membership(study, member.id) + (member.grade === 'Lead' ? ' · Lead' : '')).join(', ')}</p>
                </header>
                <ol aria-label={'Сообщения · ' + title}>
                  {study.records.filter((row) => row.channel === channel).map((row) => (
                    <li key={row.id} id={'study-event-' + row.id} className={eventId === row.id ? 'selected' : ''}>
                      <div><strong>{row.actor}</strong><span>{sources[row.source]} · E{row.id} · <time dateTime={row.at}>
                        {new Date(row.at).toLocaleTimeString('ru-RU')}
                      </time></span></div>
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
            {study.records.filter((row) => row.source === 'observer'
              && ['checkpoint', 'observation'].includes(row.kind)).map((row) => (
              <details key={row.id}><summary>Объяснение ИИ · E{row.id}</summary><p>{row.text}</p></details>
            ))}
            {study.warnings.map((warning) => (
              <article className="study-warning" key={warning.code + warning.evidence.join('-')}>
                <strong>WARNING {warning.code}</strong>
                <h4>{warning.title}</h4>
                <p>{warning.action}</p>
                <details><summary>Психологическая практика</summary><p>{warning.theory}</p>
                  {theorySources[warning.code] && <a href={theorySources[warning.code]}
                    target="_blank" rel="noreferrer">Источник теории</a>}
                </details>
                <div className="study-actions">
                  {warning.evidence.map((id) => <button key={id} onClick={() => showEvidence(id)}>E{id}</button>)}
                </div>
              </article>
            ))}
            {study.paused && <div className="study-decision">
              <h4>Новый состав пилота</h4>
              {study.recommendation ? <>
                <ul>
                  <li>Руководитель · {membership(study, study.recommendation.lead)}</li>
                  <li>Исполнитель · {membership(study, study.recommendation.engineer)}</li>
                  <li>Анализ · {membership(study, study.recommendation.analyst)}</li>
                  <li>Проверка · {membership(study, study.recommendation.qa)}</li>
                </ul>
                <p>Требуемые навыки · {study.recommendation.requiredSkills.join(', ')}</p>
              </> : <p>Нужен доступный состав с требуемыми навыками и полномочиями.</p>}
              <button className="primary" disabled={busy || !!study.pendingCheck || !study.recommendation}
                onClick={() => void decide(true)}>Применить в прогоне</button>
              <label>Что проверить<textarea rows={2} value={checkText}
                onChange={(event) => setCheckText(event.target.value)} /></label>
              <button disabled={busy || (!study.pendingCheck && !checkText.trim())} onClick={() => void requestCheck()}>
                {study.pendingCheck ? 'Повторить проверку' : 'Попросить проверку'}
              </button>
              <label>Причина продолжения штатно<textarea rows={2} value={reason}
                onChange={(event) => setReason(event.target.value)} /></label>
              <button disabled={busy || !!study.pendingCheck || !reason.trim()} onClick={() => void decide(false)}>Отклонить с причиной</button>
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
