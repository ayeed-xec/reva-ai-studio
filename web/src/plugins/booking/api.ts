import { queryOptions } from '@tanstack/react-query';
import { answerOf, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];
export type Allocation = Schemas['Allocation'];
export type AllocatedSlice = Schemas['AllocatedSlice'];
export type Booking = Schemas['Booking'];
export type BookingAction = Schemas['BookingAction'];
export type BookingBoard = Schemas['BookingBoard'];
export type BookingDay = Schemas['BookingDay'];
export type BookingPool = Schemas['BookingPool'];
export type BookingSlot = Schemas['BookingSlot'];
export type BookingState = Schemas['BookingState'];
export type Drift = Schemas['Drift'];
export type HeldBooking = Schemas['HeldBooking'];
export type LendingSwitches = Schemas['LendingSwitches'];
export type Loan = Schemas['Loan'];
export type LoanNote = Schemas['LoanNote'];
export type SliceNow = Schemas['SliceNow'];

interface HolderDeskApi {
  board: () => Promise<BookingBoard>;
  book: (startsAt: string) => Promise<Booking>;
  joinStandby: () => Promise<Booking>;
  act: (id: string, action: BookingAction) => Promise<Booking>;
}

export const holderDeskApi: Record<BookingPool, HolderDeskApi> = {
  student: {
    board: () => answerOf(studioApi.GET('/api/booking/student/board')),
    book: (startsAt) =>
      answerOf(studioApi.POST('/api/booking/student/bookings', { body: { starts_at: startsAt } })),
    joinStandby: () => answerOf(studioApi.POST('/api/booking/student/standby')),
    act: (id, action) =>
      answerOf(studioApi.POST('/api/booking/student/bookings/{id}/{action}', { params: { path: { id, action } } })),
  },
  researcher: {
    board: () => answerOf(studioApi.GET('/api/booking/researcher/board')),
    book: (startsAt) =>
      answerOf(studioApi.POST('/api/booking/researcher/bookings', { body: { starts_at: startsAt } })),
    joinStandby: () => answerOf(studioApi.POST('/api/booking/researcher/standby')),
    act: (id, action) =>
      answerOf(studioApi.POST('/api/booking/researcher/bookings/{id}/{action}', { params: { path: { id, action } } })),
  },
};

export function boardQuery(pool: BookingPool) {
  return queryOptions({
    queryKey: ['booking', pool, 'board'],
    queryFn: holderDeskApi[pool].board,
    refetchInterval: 30 * 1000,
  });
}

export const allocationQuery = queryOptions({
  queryKey: ['booking', 'allocation'],
  queryFn: () => answerOf(studioApi.GET('/api/booking/allocation')),
  refetchInterval: 30 * 1000,
});

export function releaseForAdmin(id: string): Promise<Booking> {
  return answerOf(studioApi.POST('/api/booking/allocation/bookings/{id}/release', { params: { path: { id } } }));
}

export async function queueTimeRules(): Promise<string> {
  return (await answerOf(studioApi.POST('/api/booking/allocation/time-rules'))).message;
}

export async function queueReconcile(): Promise<string> {
  return (await answerOf(studioApi.POST('/api/booking/allocation/reconcile'))).message;
}

export function setLending(lender: BookingPool, enabled: boolean): Promise<LendingSwitches> {
  return answerOf(
    studioApi.PUT('/api/booking/allocation/lending/{lender}', { params: { path: { lender } }, body: { enabled } }),
  );
}
