import type { CohortSummary, FacultyMember } from './api';

export function students(count: number) {
  return count === 1 ? '1 student' : `${String(count)} students`;
}

export function facultyNames(faculty: readonly FacultyMember[]) {
  return faculty.map((member) => member.display_name).join(', ');
}

export function cohortSubtitle(cohort: CohortSummary) {
  return `${cohort.programme ?? 'Any programme'} · Year ${String(cohort.year_of_study)} · ${students(cohort.enrolled)}`;
}
