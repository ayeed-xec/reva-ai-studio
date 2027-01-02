import { useQuery } from '@tanstack/react-query';
import { batchChoicesQuery, labChoicesQuery, type AccessRoleScope, type AccessScope } from './api';
import { STUDIO_TIME_ZONE } from '../../ui/formatDate';

export const scopeChoices: readonly { value: AccessRoleScope; label: string }[] = [
  { value: 'global', label: 'Whole studio' },
  { value: 'batch', label: 'One batch' },
  { value: 'lab', label: 'One lab' },
];

export function appliesTo(scope: AccessRoleScope): string {
  return scopeChoices.find((choice) => choice.value === scope)?.label ?? scope;
}

export interface Place {
  id: string;
  name: string;
}

export interface Places {
  batches: readonly Place[];
  labs: readonly Place[];
  nameOf: (scope: AccessScope | null) => string | null;
}

export function usePlaces(): Places {
  const batches = useQuery(batchChoicesQuery).data ?? [];
  const labs = useQuery(labChoicesQuery).data ?? [];
  const batchPlaces = batches.map((batch) => ({ id: batch.id, name: batch.name }));
  const labPlaces = labs.map((lab) => ({ id: lab.id, name: lab.title }));
  return {
    batches: batchPlaces,
    labs: labPlaces,
    nameOf: (scope) => {
      if (scope === null) {
        return null;
      }
      const found = (scope.kind === 'batch' ? batchPlaces : labPlaces).find((place) => place.id === scope.id);
      return found?.name ?? (scope.kind === 'batch' ? 'one batch' : 'one lab');
    },
  };
}

export function untilText(expiresAt: string | null): string | null {
  if (expiresAt === null) {
    return null;
  }
  const date = new Date(expiresAt);
  const sameYear = date.getFullYear() === new Date().getFullYear();
  return `until ${date.toLocaleDateString('en-GB', { timeZone: STUDIO_TIME_ZONE, day: 'numeric', month: 'long', ...(sameYear ? {} : { year: 'numeric' }) })}`;
}

export function endOfDay(date: string): string {
  return new Date(`${date}T23:59:59+05:30`).toISOString();
}

export function momentText(at: string): string {
  return new Date(at).toLocaleString('en-GB', { timeZone: STUDIO_TIME_ZONE, day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
}
