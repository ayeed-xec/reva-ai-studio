import { queryOptions, useQuery } from '@tanstack/react-query';
import { fetchShellNav } from '../api/client';

export const shellNavQuery = queryOptions({
  queryKey: ['shell', 'nav'],
  queryFn: fetchShellNav,
  staleTime: 5 * 60 * 1000,
});

export function useShellNav() {
  return useQuery(shellNavQuery);
}
