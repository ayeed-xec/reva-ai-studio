import { StudioApiError } from '../api/client';

export interface FailureMessage {
  title: string;
  detail: string;
  recovery: 'retry' | 'reload';
}

export function describeNavFailure(error: Error): FailureMessage {
  if (!(error instanceof StudioApiError)) {
    return {
      title: 'Cannot reach REVA AI Studio',
      detail: 'Check your network connection, then try again.',
      recovery: 'retry',
    };
  }
  if (error.status === 401) {
    return {
      title: 'You are signed out',
      detail: 'Your session has ended. Reload the page to sign in again with your REVA account.',
      recovery: 'reload',
    };
  }
  return {
    title: 'REVA AI Studio could not load your workspace',
    detail: `The server answered with status ${String(error.status)}. Try again in a minute; if it keeps failing, tell the AI Lab administrators.`,
    recovery: 'retry',
  };
}

export function isWorthRetrying(failureCount: number, error: Error) {
  const refusedByServer = error instanceof StudioApiError && error.status < 500;
  return !refusedByServer && failureCount < 2;
}
