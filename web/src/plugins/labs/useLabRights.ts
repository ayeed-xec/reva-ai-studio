import { useShellNav } from '../../shell/useShellNav';
import type { LabTeamMember } from './api';

export function useLabRights(team: readonly LabTeamMember[]) {
  const person = useShellNav().data?.person;
  if (person === undefined) {
    return { canEdit: false, isAdmin: false };
  }
  const isAdmin = person.roles.includes('Admin');
  const leads = team.some((member) => member.role === 'lead' && member.display_name === person.display_name);
  return { canEdit: isAdmin || leads, isAdmin };
}
