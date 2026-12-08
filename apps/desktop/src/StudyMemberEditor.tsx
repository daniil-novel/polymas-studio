import { useState } from 'react';
import { X } from 'lucide-react';
import { authoredFields, PortraitFields, portraitLimit, textSize } from './AgentPortraitEditor';
import { Modal } from './Modal';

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
}
export interface MemberPatch {
  memberId: string;
  portraitVersion: number;
  fields: Record<string, string>;
  teamRoles: string[];
  skills: string[];
}

export function StudyMemberEditor({ member, roles, onClose, onSave }: {
  member: StudyMember;
  roles: string[];
  onClose: () => void;
  onSave: (patch: MemberPatch) => Promise<void>;
}) {
  const [draft, setDraft] = useState(member.portrait.fields);
  const [teamRoles, setTeamRoles] = useState(member.teamRoles);
  const [skills, setSkills] = useState(member.skills.join(', '));
  const [error, setError] = useState('');
  const [saving, setSaving] = useState(false);
  const fields = authoredFields(draft);
  const oversized = textSize(fields) > portraitLimit;
  async function save() {
    setSaving(true);
    setError('');
    try {
      await onSave({
        memberId: member.id,
        portraitVersion: member.portrait.version,
        fields,
        teamRoles,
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
        <h2>{member.name} · {member.role}</h2>
        <button aria-label="Закрыть" disabled={saving} onClick={onClose}><X size={18}/></button>
      </header>
      <div className="study-member-fields">
        <fieldset><legend>Командные роли Белбина</legend>
          {roles.map((role) => (
            <label key={role}>
              <input type="checkbox" checked={teamRoles.includes(role)}
                disabled={saving || (!teamRoles.includes(role) && teamRoles.length >= 2)}
                onChange={(event) => setTeamRoles(event.target.checked
                  ? [...teamRoles, role] : teamRoles.filter((item) => item !== role))}/>
              {role}
            </label>
          ))}
        </fieldset>
        <label>Навыки через запятую
          <input value={skills} maxLength={1000} disabled={saving}
            onChange={(event) => setSkills(event.target.value)} />
        </label>
      </div>
      <PortraitFields draft={draft} editable={!saving} onChange={setDraft} />
      {(error || oversized) && <p role="alert">{error || 'Предел портрета — 16 КиБ текста'}</p>}
      <footer className="dialog-actions">
        <button className="primary" disabled={saving || oversized || teamRoles.length === 0} onClick={() => void save()}>
          Сохранить участника
        </button>
      </footer>
    </Modal>
  );
}
