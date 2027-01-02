import { queryOptions } from '@tanstack/react-query';
import { answerOf, completed, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];
export type Allocation = Schemas['Allocation'];
export type AllocatedSlice = Schemas['AllocatedSlice'];
export type Booking = Schemas['Booking'];
export type BookingAction = Schemas['BookingAction'];
export type BookingBoard = Schemas['BookingBoard'];
export type BookingDay = Schemas['BookingDay'];
export type BookingKind = Schemas['BookingKind'];
export type AidaptivOffer = Schemas['AidaptivOffer'];
export type BookingPool = Schemas['BookingPool'];
export type BookingSlot = Schemas['BookingSlot'];
export type BookingState = Schemas['BookingState'];
export type Drift = Schemas['Drift'];
export type UnreadNamespace = Schemas['UnreadNamespace'];
export type HeldBooking = Schemas['HeldBooking'];
export type LendingSwitches = Schemas['LendingSwitches'];
export type Loan = Schemas['Loan'];
export type LoanNote = Schemas['LoanNote'];
export type SliceNow = Schemas['SliceNow'];

interface HolderDeskApi {
  board: () => Promise<BookingBoard>;
  book: (startsAt: string, kind: BookingKind) => Promise<Booking>;
  joinStandby: () => Promise<Booking>;
  act: (id: string, action: BookingAction) => Promise<Booking>;
}

export type HolderPool = Extract<BookingPool, 'researcher'>;

export const holderDeskApi: Record<HolderPool, HolderDeskApi> = {
  researcher: {
    board: () => answerOf(studioApi.GET('/api/booking/researcher/board')),
    book: (startsAt, kind) =>
      answerOf(studioApi.POST('/api/booking/researcher/bookings', { body: { starts_at: startsAt, kind } })),
    joinStandby: () => answerOf(studioApi.POST('/api/booking/researcher/standby')),
    act: (id, action) =>
      answerOf(studioApi.POST('/api/booking/researcher/bookings/{id}/{action}', { params: { path: { id, action } } })),
  },
};

export function boardQuery(pool: HolderPool) {
  return queryOptions({
    queryKey: ['booking', pool, 'board'],
    queryFn: holderDeskApi[pool].board,
    refetchInterval: 15 * 1000,
  });
}

export const allocationQuery = queryOptions({
  queryKey: ['booking', 'allocation'],
  queryFn: () => answerOf(studioApi.GET('/api/booking/allocation')),
  refetchInterval: 15 * 1000,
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

export type CardChoice = Schemas['CardChoice'];
export type CardHold = Schemas['CardHold'];
export type CardSize = CardChoice['size_gb'];

export const cardApi = {
  mine: () => answerOf(studioApi.GET('/api/booking/cards/holds')),
  release: (id: string) =>
    completed(studioApi.POST('/api/booking/cards/holds/{id}/release', { params: { path: { id } } })),
  menu: (startsAt: string, endsAt: string) =>
    answerOf(studioApi.GET('/api/booking/cards/menu', { params: { query: { starts_at: startsAt, ends_at: endsAt } } })),
  book: (sizeGb: CardSize, startsAt: string, endsAt: string) =>
    answerOf(
      studioApi.POST('/api/booking/cards/holds', {
        body: { size_gb: sizeGb, starts_at: startsAt, ends_at: endsAt },
      }),
    ),
};

export function cardMenuQuery(startsAt: string, endsAt: string) {
  return queryOptions({
    queryKey: ['booking', 'cards', 'menu', startsAt, endsAt],
    queryFn: () => cardApi.menu(startsAt, endsAt),
  });
}

export const cardHoldsQuery = queryOptions({
  queryKey: ['booking', 'cards', 'mine'],
  queryFn: cardApi.mine,
  refetchInterval: 30 * 1000,
});
