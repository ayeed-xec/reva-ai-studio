import type { UseQueryResult } from '@tanstack/react-query';
import type { ReactNode } from 'react';
import { StudioApiError } from '../api/client';
import { DeniedState, ErrorState, LoadingState } from '../ui/states';

interface QueryStatusProps<T> {
  query: UseQueryResult<T>;
  loading: string;
  failure: string;
  children: (data: T) => ReactNode;
}

export function QueryStatus<T>({ query, loading, failure, children }: QueryStatusProps<T>) {
  if (query.isPending) {
    return <LoadingState label={loading} />;
  }
  if (query.isError) {
    const { error } = query;
    if (error instanceof StudioApiError && error.status === 403) {
      return (
        <DeniedState detail="Your REVA account does not include this area of the studio. Ask the AI Lab administrators if you need it." />
      );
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