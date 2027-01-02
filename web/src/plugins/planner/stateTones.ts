import type { PillTone } from '../../ui/Pill';
import type { Reservation } from './api';

export const stateTones: Record<Reservation['state'], PillTone> = {
  requested: 'warn',
  confirmed: 'ok',
  declined: 'err',
  cancelled: 'neutral',
  finished: 'neutral',
};
