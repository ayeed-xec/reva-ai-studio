import { http, HttpResponse } from 'msw';
import type { ShellNav } from '../api/client';
import { studentNav } from './navigation';

export function serveShellNav(nav: ShellNav) {
  return http.get('*/api/shell/nav', () => HttpResponse.json(nav));
}

export function failShellNav(status: number, message: string) {
  return http.get('*/api/shell/nav', () => HttpResponse.json({ message }, { status }));
}

export const handlers = [serveShellNav(studentNav)];
