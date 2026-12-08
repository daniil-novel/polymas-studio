import { useState } from 'react';
import { X } from 'lucide-react';
import catalog from '../../../contracts/portrait-fields.json';
import { Modal } from './Modal';
import type { Command } from './RoleEditor';
import type { Snapshot } from './types';
import './portrait.css';

export function AgentPortraitEditor({
  agentId,
  snapshot,
  command,
  connected,
  onClose,
}: {
  agentId: string;
  snapshot: Snapshot;
  command: Command;
  connected: boolean;
  onClose: () => void;
}) {
  const agent = snapshot.config.value.registry.agents.find((entry) => entry.id === agentId);
  const current = snapshot.config.value.registry.portraits?.[agentId];
  const [version, setVersion] = useState(current?.version ?? 0);
  const [draft, setDraft] = useState(current?.fields ?? {});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const stale = version !== (current?.version ?? 0);
  const fields = authoredFields(draft);
  const size = textSize(fields);
  const editable = connected && agent?.status !== 'archived' && Boolean(agent) && !busy;
  async function save() {
    if (!editable || stale || size > portraitLimit) return;
    setBusy(true);
    setError('');
    try {
      await command('/api/configure', {
        revision: snapshot.config.revision,
        command: { type: 'set_agent_portrait', agentId, expectedVersion: version, fields },
      });
      onClose();
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : 'Портрет не удалось сохранить');
    } finally {
      setBusy(false);
    }
  }
  return (
    <Modal label="Портрет агента" onClose={() => !busy && onClose()} className="portrait-modal">
      <header className="modal-heading">
        <h2>Портрет агента · {agent?.name ?? agentId}</h2>
        <button aria-label="Закрыть" disabled={busy} onClick={onClose}><X size={18} /></button>
      </header>
      <PortraitFields draft={draft} editable={editable} onChange={setDraft} />
      {(error || stale || size > portraitLimit) && (
        <p role="alert">{error || (stale ? 'Версия портрета изменилась' : 'Предел портрета — 16 КиБ текста')}</p>
      )}
      <footer className="dialog-actions">
        {stale && <button onClick={() => {
          if (!window.confirm('Загрузить сохранённую версию и заменить черновик?')) return;
          setDraft(current?.fields ?? {});
          setVersion(current?.version ?? 0);
          setError('');
        }}>Загрузить сохранённую версию</button>}
        <button className="primary" disabled={!editable || stale || size > portraitLimit}
          onClick={() => void save()}>Сохранить портрет</button>
      </footer>
    </Modal>
  );
}


export const portraitLimit = 16_384;
export function authoredFields(draft: Record<string, string>) {
  return Object.fromEntries(
    Object.keys(draft).sort().filter((id) => draft[id].trim()).map((id) => [id, draft[id]]),
  );
}
export function textSize(fields: Record<string, string>) {
  return Object.values(fields).reduce((sum, value) => sum + new TextEncoder().encode(value).length, 0);
}

export function PortraitFields({ draft, editable, onChange }: {
  draft: Record<string, string>;
  editable: boolean;
  onChange: (value: Record<string, string>) => void;
}) {
  const fields = Object.fromEntries(
    Object.keys(draft).sort().filter((id) => draft[id].trim()).map((id) => [id, draft[id]]),
  );
  const preview = Object.keys(fields).length
    ? catalog.instruction + '\n\nПОРТРЕТ АГЕНТА\n' + JSON.stringify(fields)
    : 'Заполните поля, чтобы увидеть блок инструкций.';
  return (
      <div className="portrait-grid">
        <div className="portrait-fields">
          {catalog.groups.map(({title, fields: entries}, index) => (
            <details key={title} open={index === 0 || index === catalog.groups.length - 1}>
              <summary>{title}</summary>
              {entries.map(({id, label}) => (
                <label key={id}>{label}
                  <textarea aria-label={label} rows={2} value={draft[id] ?? ''} disabled={!editable}
                    onChange={(event) => onChange({ ...draft, [id]: event.target.value })} />
                </label>
              ))}
            </details>
          ))}
        </div>
        <section className="portrait-preview" aria-label="Предпросмотр инструкции">
          <h3>Системная инструкция</h3>
          <pre>{preview}</pre>
        </section>
      </div>
  );
}
