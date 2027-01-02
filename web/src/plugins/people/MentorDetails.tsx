import { useQuery } from '@tanstack/react-query';
import { StudioApiError } from '../../api/client';
import { staffDetailsQuery } from './api';

export function MentorDetailsLine({ user }: { user: string }) {
  const query = useQuery({ ...staffDetailsQuery(user), retry: false });
  if (query.data === undefined) {
    if (query.error instanceof StudioApiError && query.error.status !== 422) {
      return <span className="text-sm font-normal text-muted">Details could not be loaded</span>;
    }
    return null;
  }
  const parts = [
    query.data.employee_id === null || query.data.employee_id === undefined ? null : `ID ${query.data.employee_id}`,
    query.data.department ?? null,
    query.data.phone ?? null,
  ].filter((part) => part !== null);
  return <span className="text-sm font-normal text-muted">{parts.length === 0 ? 'No staff details yet' : parts.join(', ')}</span>;
}
