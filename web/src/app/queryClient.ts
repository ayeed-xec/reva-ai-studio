import { QueryClient } from '@tanstack/react-query';
import { isWorthRetrying } from '../shell/failure';

export function createStudioQueryClient() {
  return new QueryClient({
    defaultOptions: {
      queries: { retry: isWorthRetrying, staleTime: 10 * 1000 },
    },
  });
}
