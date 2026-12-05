import type { PillTone } from '../../ui/Pill';
import type { ComputeRequest } from './api';

const dateFormat = new Intl.DateTimeFormat('en-IN', { day: 'numeric', month: 'short', year: 'numeric' });
const DEFAULT_EXPIRY_DAYS = 90;

export function hoursLeft(minutes: number): string {
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (hours === 0) {
    return `${String(rest)} min`;
  }
  return rest === 0 ? `${String(hours)} h` : `${String(hours)} h ${String(rest)} min`;
}

export function hoursCount(hours: number): string {
  return hours === 1 ? '1 hour' : `${String(hours)} hours`;
}

export function dayOf(iso: string): string {
  return dateFormat.format(new Date(iso));
}

export function shareName(gb: number): string {
  return `GPU share (${String(gb)} GB)`;
}

export function dateInputValue(date: Date): string {
  const month = String(date.getMonth() + 1).padStart(2, '0');
  const day = String(date.getDate()).padStart(2, '0');
  return `${String(date.getFullYear())}-${month}-${day}`;
}

export function defaultExpiry(): string {
  const date = new Date();
  date.setDate(date.getDate() + DEFAULT_EXPIRY_DAYS);
  return dateInputValue(date);
}

export function endOfDay(value: string): string {
  return new Date(`${value}T23:59`).toISOString();
}

export function isOpen(request: ComputeRequest): boolean {
  return request.status === 'pending' || request.status === 'endorsed';
}

export function studentStatus(request: ComputeRequest): { label: string; tone: PillTone } {
  switch (request.status) {
    case 'pending':
      return request.needs_support
        ? { label: 'Waiting for your teacher', tone: 'warn' }
        : { label: 'Waiting for the AI Lab administrators', tone: 'warn' };
    case 'endorsed':
      return { label: 'Your teacher agreed; waiting for the administrators', tone: 'info' };
    case 'approved':
      return { label: 'Approved', tone: 'ok' };
    case 'declined':
      return { label: 'Declined', tone: 'err' };
  }
}

export function outcome(request: ComputeRequest): string {
  if (request.status === 'approved') {
    const granted = hoursCount(request.granted_hours ?? 0);
    const until = request.expires_at === null ? '' : `, to use before ${dayOf(request.expires_at)}`;
    return `${granted} granted${until}`;
  }
  return request.decision_note ?? '';
}
