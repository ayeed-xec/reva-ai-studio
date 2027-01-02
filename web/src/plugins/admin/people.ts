import type { AdminPerson } from './api';
import { formatDateTime } from '../../ui/formatDate';

export function personName(person: AdminPerson): string {
  return person.display_name ?? `Account ${person.id.slice(0, 8)}`;
}

export function formatClock(at: string): string {
  return formatDateTime(at).split(', ').at(-1) ?? '';
}

export function formatMoment(at: string): string {
  return formatDateTime(at);
}
