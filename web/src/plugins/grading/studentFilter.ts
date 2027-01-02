import type { ReviewRow } from './api';

export type Show = 'all' | 'check' | 'late' | 'changed';

export function matchesShow(row: ReviewRow, show: Show) {
  switch (show) {
    case 'all':
      return true;
    case 'check':
      return row.state === 'stopped' || row.state === 'timed_out';
    case 'late':
      return row.late;
    case 'changed':
      return row.adjusted;
  }
}
