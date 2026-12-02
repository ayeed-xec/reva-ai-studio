import '@testing-library/jest-dom/vitest';
import { cleanup } from '@testing-library/react';
import { afterAll, afterEach } from 'vitest';
import { resetMockSession } from '../mocks/handlers';
import { server } from '../mocks/server';
import { useShellStore } from '../shell/shellStore';
import { useToasts } from '../ui/toasts';

server.listen({ onUnhandledRequest: 'error' });

afterEach(() => {
  cleanup();
  server.resetHandlers();
  resetMockSession();
  useShellStore.setState({ navOpen: false });
  useToasts.setState({ toasts: [], issued: 0 });
});

afterAll(() => {
  server.close();
});
