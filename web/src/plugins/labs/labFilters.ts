import { courseNumber, subjects, topicOf, type Subject } from '../../shell/programme';

export type SubjectChoice = Subject | 'all';

export const searchFrom = 7;

export function subjectOf(value: string | null): SubjectChoice {
  return subjects.find((subject) => subject.value === value)?.value ?? 'all';
}

export function inSubject(code: string, subject: SubjectChoice) {
  return subject === 'all' || topicOf(code)?.subject === subject;
}

export function matchesLab(code: string, title: string, search: string, subject: SubjectChoice) {
  const words = `${code} ${title} ${topicOf(code)?.topic ?? ''}`.toLowerCase();
  return words.includes(search.trim().toLowerCase()) && inSubject(code, subject);
}

export function deviceOf(code: string) {
  const known = topicOf(code);
  if (known === undefined) {
    return null;
  }
  return known.gpu ? 'GPU' : 'CPU';
}

export function byCourse(one: string, other: string) {
  const last = Number.MAX_SAFE_INTEGER;
  return (courseNumber(one) ?? last) - (courseNumber(other) ?? last) || one.localeCompare(other);
}
