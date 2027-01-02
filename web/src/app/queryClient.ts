import { MutationCache, QueryCache, QueryClient } from '@tanstack/react-query';
import { isSignedOut, isWorthRetrying } from '../shell/failure';
import { shellNavQuery } from '../shell/useShellNav';

export function createStudioQueryClient() {
  const recheckSession = (error: Error) => {
    if (isSignedOut(error) && client.getQueryState(shellNavQuery.queryKey)?.status === 'success') {
      void client.invalidateQueries({ queryKey: shellNavQuery.queryKey });
    }
  };
  const client = new QueryClient({
    queryCache: new QueryCache({ onError: recheckSession }),
    mutationCache: new MutationCache({ onError: recheckSession }),
    defaultOptions: {
      queries: { retry: isWorthRetrying, staleTime: 10 * 1000 },
    },
  });
  return client;
}
