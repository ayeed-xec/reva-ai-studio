import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useToasts } from '../../ui/toasts';
import { allocationQuery, queueReconcile, queueTimeRules, releaseForAdmin } from './api';
import { duration } from './format';
import { refusalMessage } from './useHolderDesk';

export function useAllocation() {
  const allocation = useQuery(allocationQuery);
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const refresh = () => queryClient.invalidateQueries({ queryKey: allocationQuery.queryKey });
  const refuse = (error: Error) => {
    show(refusalMessage(error), 'err');
  };
  const queued = (message: string) => {
    show(message, 'info');
  };

  const release = useMutation({
    mutationFn: releaseForAdmin,
    onSuccess: (booking) => {
      const slice = booking.slice_id ?? 'the slice';
      show(
        booking.state === 'completed'
          ? `Stopped the session on ${slice}. ${duration(booking.minutes_held ?? 0)} of GPU time was charged.`
          : `Cancelled the booking on ${slice}. The slot is offered to standby.`,
        'ok',
      );
    },
    onError: refuse,
    onSettled: refresh,
  });
  const timeRules = useMutation({ mutationFn: queueTimeRules, onSuccess: queued, onError: refuse });
  const reconcile = useMutation({ mutationFn: queueReconcile, onSuccess: queued, onError: refuse });

  return { allocation, release, timeRules, reconcile };
}
