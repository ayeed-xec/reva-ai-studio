import { useQuery } from '@tanstack/react-query';
import { myLabsQuery } from './api';

export function useLabCovers() {
  const labs = useQuery({ ...myLabsQuery, retry: false });
  const ids = new Map((labs.data ?? []).map((lab) => [lab.slug, lab.id]));
  return (code: string) => ids.get(code) ?? null;
}
