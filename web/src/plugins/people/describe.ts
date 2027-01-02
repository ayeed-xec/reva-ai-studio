import type { BatchTeacher, CohortSummary, FacultyMember } from './api';

export function students(count: number, qualifier?: string) {
  const noun = count === 1 ? 'student' : 'students';
  if (qualifier === undefined) {
    return `${String(count)} ${noun}`;
  }
  return qualifier === 'new' ? `${String(count)} new ${noun}` : `${String(count)} ${noun} ${qualifier}`;
}

export function facultyNames(faculty: readonly FacultyMember[]) {
  return faculty.map((member) => member.display_name).join(', ');
}

export function roleLabel(member: BatchTeacher) {
  return member.role === 'teacher' ? 'Teacher' : 'Teaching assistant';
}

export function programmeAndYear(cohort: CohortSummary) {
  return `${cohort.programme ?? 'Any programme'}, year ${String(cohort.year_of_study)}`;
}

export function cohortSubtitle(cohort: CohortSummary) {
  return `${programmeAndYear(cohort)}, ${students(cohort.enrolled)}`;
}
