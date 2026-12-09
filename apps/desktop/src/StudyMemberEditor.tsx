import { useState } from 'react';
import { X } from 'lucide-react';
import { authoredFields, PortraitFields, portraitLimit, textSize } from './AgentPortraitEditor';
import { Modal } from './Modal';

export interface Availability {
  available: boolean;
  load: number;
  capacity: number;
  canLead: boolean;
  pilotOpenness: number;
}

export interface StudyMember {
  id: string;
  name: string;
  channel: string;
  role: string;
  grade: string;
  source: string;
  teamRoles: string[];
  skills: string[];
  portrait: { version: number; fields: Record<string, string> };
  availability: Availability;
  participantName?: string;
}
export interface MemberPatch {
  memberId: string;
  portraitVersion: number;
  fields: Record<string, string>;
  teamRoles: string[];
  skills: string[];
  availability: Availability;
}

export function StudyMemberEditor({ member, roles, profileLocked, onClose, onSave }: {
  member: StudyMember;
  roles: string[];
  profileLocked: boolean;
  onClose: () => void;
  onSave: (patch: MemberPatch) => Promise<void>;
}) {
  const [draft, setDraft] = useState(member.portrait.fields);
  const [teamRoles, setTeamRoles] = useState(member.teamRoles);
  const [availability, setAvailability] = useState(member.availability);
  const [skills, setSkills] = useState(member.skills.join(', '));
  const [error, setError] = useState('');
  const [saving, setSaving] = useState(false);
  const fields = authoredFields(draft);
  const oversized = textSize(fields) > portraitLimit;
  const validLoad = Number.isInteger(availability.load) && Number.isInteger(availability.capacity)
    && availability.load >= 0 && availability.capacity > 0 && availability.capacity <= 20
    && availability.load <= availability.capacity;
  async function save() {
    setSaving(true);
    setError('');
    try {
      await onSave({
        memberId: member.id,
        portraitVersion: member.portrait.version,
        fields,
        teamRoles,
        availability,
        skills: skills.split(',').map((skill) => skill.trim()).filter(Boolean),
      });
      onClose();
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : 'Изменения не сохранены');
    } finally {
      setSaving(false);
    }
  }

  return (
    <Modal label={'Участник сценария · ' + member.name} onClose={() => !saving && onClose()}
      className="portrait-modal">
      <header className="modal-heading">
        <h2>{member.participantName || member.portrait.fields.displayName || member.name} · {member.name}</h2>
        <button aria-label="Закрыть" disabled={saving} onClick={onClose}><X size={18}/></button>
      </header>
      <div className="study-member-fields">
        <fieldset><legend>Командные роли Белбина</legend>
          {roles.map((role) => (
            <label key={role}>
              <input type="checkbox" checked={teamRoles.includes(role)}
                disabled={saving || profileLocked || (!teamRoles.includes(role) && teamRoles.length >= 2)}
                onChange={(event) => setTeamRoles(event.target.checked
                  ? [...teamRoles, role] : teamRoles.filter((item) => item !== role))}/>
              {role}
            </label>
          ))}
        </fieldset>
        <label>Навыки через запятую
          <input value={skills} maxLength={1000} disabled={saving || profileLocked}
            onChange={(event) => setSkills(event.target.value)} />
        </label>
      </div>
      <fieldset className="study-availability"><legend>Доступность для назначения</legend>
        <label><input type="checkbox" checked={availability.available} disabled={saving}
          onChange={(event) => setAvailability({ ...availability, available: event.target.checked })} />Доступен</label>
        <label>Текущая загрузка<input type="number" min={0} max={availability.capacity}
          value={availability.load} disabled={saving}
          onChange={(event) => setAvailability({ ...availability, load: event.target.valueAsNumber })} /></label>
        <label>Лимит задач<input type="number" min={1} max={20} value={availability.capacity} disabled={saving}
          onChange={(event) => setAvailability({ ...availability, capacity: event.target.valueAsNumber })} /></label>
        <label><input type="checkbox" checked={availability.canLead} disabled={saving}
          onChange={(event) => setAvailability({ ...availability, canLead: event.target.checked })} />Может руководить пилотом</label>
        <label>Открытость к ограниченному эксперименту
          <select aria-label="Открытость к ограниченному эксперименту" value={availability.pilotOpenness} disabled={saving}
            onChange={(event) => setAvailability({ ...availability, pilotOpenness: Number(event.target.value) })}>
            <option value={0}>0 · Предпочитает известный процесс</option>
            <option value={1}>1</option><option value={2}>2 · Обсуждает при наличии критериев</option>
            <option value={3}>3</option><option value={4}>4 · Поддерживает обратимый эксперимент</option>
          </select>
        </label>
      </fieldset>
      {profileLocked && <p>Портрет закреплён за начатым прогоном.</p>}
      <PortraitFields draft={draft} editable={!saving && !profileLocked} onChange={setDraft} />
      {(error || oversized) && <p role="alert">{error || 'Предел портрета — 16 КиБ текста'}</p>}
      <footer className="dialog-actions">
        <button className="primary" disabled={saving || oversized || !validLoad || teamRoles.length === 0} onClick={() => void save()}>
          Сохранить участника
        </button>
      </footer>
    </Modal>
  );
}
