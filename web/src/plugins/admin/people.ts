import type { AdminPerson } from './api';

export function personName(person: AdminPerson): string {
  return person.display_name ?? `Account ${person.id.slice(0, 8)}`;
}

export function formatMoment(at: string): string {
  return new Date(at).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'medium' });
}
