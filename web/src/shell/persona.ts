import type { Persona } from '../api/client';

export const personaLabels: Record<Persona, string> = {
  student: 'Student',
  faculty: 'Faculty',
  researcher: 'Researcher',
  admin: 'Admin',
};

export function initials(displayName: string) {
  const words = displayName.trim().split(/\s+/);
  const first = words.at(0) ?? '';
  const last = words.length > 1 ? (words.at(-1) ?? '') : '';
  return `${first.charAt(0)}${last.charAt(0)}`.toUpperCase();
}
