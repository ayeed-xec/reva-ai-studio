import { formatDate } from '../../ui/formatDate';
import type { UserSummary } from './api';

export function lastSignIn(user: UserSummary) {
  return user.signed_in_at === null ? 'Never signed in' : formatDate(user.signed_in_at);
}

export function contactOf(user: UserSummary) {
  return user.email ?? user.username ?? '';
}
