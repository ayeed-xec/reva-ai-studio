import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useToasts } from '../../ui/toasts';
import { accessKeysQuery, createAccessKey, revokeAccessKey, type AccessKey, type CreatedAccessKey, type KeyLifetimeDays } from './api';

interface NewKey {
  name: string;
  lifetimeDays: KeyLifetimeDays;
}

export function useCreateAccessKey(onCreated: (key: CreatedAccessKey) => void) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ name, lifetimeDays }: NewKey) => createAccessKey(name, lifetimeDays),
    onSuccess: (key) => {
      void queryClient.invalidateQueries({ queryKey: accessKeysQuery.queryKey });
      onCreated(key);
    },
  });
}

export function useRevokeAccessKey() {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  return useMutation({
    mutationFn: (key: AccessKey) => revokeAccessKey(key.id),
    onSuccess: (_done, key) => {
      void queryClient.invalidateQueries({ queryKey: accessKeysQuery.queryKey });
      show(`Revoked "${key.name}". Anything still using it stops working now.`, 'ok');
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
}
