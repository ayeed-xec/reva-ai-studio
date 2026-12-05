import type { StudioRole } from './api';

export const personaKeys = ['admin', 'faculty', 'student', 'researcher', 'management'] as const;

export function isPersona(key: string): boolean {
  return personaKeys.some((persona) => persona === key);
}

export function personaRoles(roles: readonly StudioRole[]): StudioRole[] {
  return personaKeys.flatMap((key) => roles.filter((role) => role.key === key));
}
