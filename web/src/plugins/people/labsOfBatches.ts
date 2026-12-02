import { useQueries, useQuery } from '@tanstack/react-query';
import { labDetailQuery, labsQuery } from './api';

export interface BatchLab {
  lab: string;
  title: string;
  hasLead: boolean;
  opensAt: string;
  dueAt: string;
}

export function useLabsOfBatches() {
  const labs = useQuery({ ...labsQuery, retry: false });
  const details = useQueries({
    queries: (labs.data ?? []).map((lab) => ({ ...labDetailQuery(lab.id), retry: false })),
  });
  const byBatch = new Map<string, BatchLab[]>();
  for (const { data } of details) {
    if (data === undefined) {
      continue;
    }
    for (const assignment of data.assignments) {
      const entry = {
        lab: data.id,
        title: data.title,
        hasLead: data.team.some((member) => member.role === 'lead'),
        opensAt: assignment.opens_at,
        dueAt: assignment.due_at,
      };
      byBatch.set(assignment.cohort_id, [...(byBatch.get(assignment.cohort_id) ?? []), entry]);
    }
  }
  return {
    byBatch,
    available: labs.isSuccess,
    loading: labs.isPending || details.some((detail) => detail.isPending),
  };
}
