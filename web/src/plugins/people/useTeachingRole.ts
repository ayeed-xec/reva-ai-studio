import { useShellNav } from '../../shell/useShellNav';
import type { CohortSummary } from './api';

export function useCanImport(faculty: CohortSummary['faculty']) {
  const person = useShellNav().data?.person;
  if (person === undefined) {
    return false;
  }
  if (person.roles.includes('Admin')) {
    return true;
  }
  return !faculty.some((member) => member.display_name === person.display_name && member.role === 'teaching_assistant');
}
