import type { AccessChange } from './api';
import type { Places } from './places';
import { untilText } from './places';

function detailText(change: AccessChange, key: string): unknown {
  const { detail } = change;
  return typeof detail === 'object' && detail !== null ? (detail as Record<string, unknown>)[key] : undefined;
}

function expiry(change: AccessChange): string | null {
  const expiresAt = detailText(change, 'expires_at');
  return typeof expiresAt === 'string' ? untilText(expiresAt) : null;
}

function place(change: AccessChange, places: Places): string | null {
  const name = places.nameOf(change.scope);
  return name === null ? null : `for ${name}`;
}

function joined(parts: readonly (string | null)[]): string {
  return parts.filter((part) => part !== null).join(' ');
}

export function describeChange(change: AccessChange, places: Places): string {
  const actor = change.actor?.display_name ?? 'The studio';
  const person = change.person?.display_name ?? 'someone';
  const role = change.role_name;
  switch (change.action) {
    case 'role_created':
      return `${actor} created the role ${role}.`;
    case 'role_edited':
      return `${actor} changed what the role ${role} can do.`;
    case 'role_deleted':
      return `${actor} deleted the role ${role}.`;
    case 'assigned':
      return `${joined([actor, 'gave', person, 'the role', role, place(change, places), expiry(change)])}.`;
    case 'unassigned':
      return `${joined([actor, 'removed the role', role, 'from', person, place(change, places)])}.`;
    case 'expired':
      return `${person}'s role ${role} ended.`;
    case 'directory_sync':
      return detailText(change, 'removed') === true
        ? `REVA sign-in removed the role ${role} from ${person}.`
        : `REVA sign-in gave ${person} the role ${role}.`;
    case 'kept_last_admin':
      return `REVA sign-in kept ${person} as an administrator because nobody else could manage roles.`;
  }
}
