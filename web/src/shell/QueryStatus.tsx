import type { UseQueryResult } from '@tanstack/react-query';
import { useContext, type ReactNode } from 'react';
import { StudioApiError } from '../api/client';
import { DeniedState, ErrorState, LoadingState } from '../ui/states';
import { audienceOf, deniedDetail, featureOffDetail } from './audience';
import { WorkspaceContext } from './workspace';

interface QueryStatusProps<T> {
  query: UseQueryResult<T>;
  loading: string;
  failure: string;
  children: (data: T) => ReactNode;
}

export function Refused({ error }: { error: StudioApiError }) {
  const roles = useContext(WorkspaceContext)?.person.roles ?? [];
  if (error.code === 'feature_off') {
    return <DeniedState title="This feature is turned off" detail={featureOffDetail(roles.includes('Admin'))} />;
  }
  return <DeniedState detail={deniedDetail(audienceOf(roles))} />;
}

export function QueryStatus<T>({ query, loading, failure, children }: QueryStatusProps<T>) {
  if (query.isPending) {
    return <LoadingState label={loading} />;
  }
  if (query.isError) {
    const { error } = query;
    if (error instanceof StudioApiError && error.status === 403) {
      return <Refused error={error} />;
    }
    return (
      <ErrorState
        title={failure}
        detail={error instanceof StudioApiError ? error.message : 'Check your network connection, then try again.'}
        onRetry={() => {
          void query.refetch();
        }}
      />
    );
  }
  return <>{children(query.data)}</>;
}
