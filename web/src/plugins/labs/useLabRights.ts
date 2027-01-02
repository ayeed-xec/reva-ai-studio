import { useQuery } from '@tanstack/react-query';
import { useRights } from '../../shell/useRights';
import { batchChoicesQuery } from './api';

export function useLabRights(lab: string) {
  const rights = useRights();
  return {
    loaded: rights.loaded,
    canEdit: rights.onLab('labs.author', lab),
    canManage: rights.onLab('labs.manage_team', lab),
  };
}

export function useBatchChoices() {
  const rights = useRights();
  const everyBatch = rights.everywhere('people.manage_cohorts');
  return useQuery({ ...batchChoicesQuery(everyBatch), enabled: rights.loaded });
}

export function useManagesBatches() {
  return useRights().everywhere('people.manage_cohorts');
}
