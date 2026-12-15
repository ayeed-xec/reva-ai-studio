import { act, screen, waitFor } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins as livePlugins } from '..';
import { extensionsPlugin } from '.';

const plugins = [...livePlugins, extensionsPlugin];
import { addonsStudentNav, extensionsHandlers, helloPage } from './extensions.fixtures';
import { refusedMessage } from './frameBridge';

const savedPage = '<!doctype html><html><body><main><p role="status">Thank you. Your feedback is saved.</p></main></body></html>';

interface Received {
  method: string;
  path: string;
  body: string;
  contentType: string | null;
  site: string | null;
}

let received: Received[] = [];

beforeEach(() => {
  received = [];
  server.use(
    ...extensionsHandlers,
    http.all('*/api/ext/*', async ({ request }) => {
      const url = new URL(request.url);
      received.push({
        method: request.method,
        path: url.pathname + url.search,
        body: await request.text(),
        contentType: request.headers.get('content-type'),
        site: request.headers.get('sec-fetch-site'),
      });
      if (url.pathname.endsWith('/refused')) {
        return HttpResponse.json(
          { code: 'forbidden', message: 'Your account does not have the labs.publish permission this add-on page needs.' },
          { status: 403 },
        );
      }
      return new HttpResponse(savedPage, { headers: { 'Content-Type': 'text/html; charset=utf-8' } });
    }),
  );
});

afterEach(() => {
  vi.restoreAllMocks();
});

async function openFrame() {
  renderStudio({ plugins, nav: addonsStudentNav, path: `/addons/${helloPage.extension_id}${helloPage.path}` });
  const frame = await screen.findByTitle<HTMLIFrameElement>('Hello');
  const page = frame.contentWindow;
  if (page === null) {
    throw new Error('the frame has no window');
  }
  const answered = vi.spyOn(page, 'postMessage').mockImplementation(() => undefined);
  return { page, answered };
}

function ask(source: Window, request: Record<string, unknown>) {
  act(() => {
    window.dispatchEvent(new MessageEvent('message', { source, data: { kind: 'studio-ext-request', ...request } }));
  });
}

const rating = {
  method: 'POST',
  path: '/api/ext/hellopy/feedback',
  body: 'lab=a1&rating=4',
  contentType: 'application/x-www-form-urlencoded',
};

describe('the add-on frame bridge in the shell', () => {
  it('sends_a_form_from_its_own_frame_with_the_session_and_shows_the_answer_page_in_the_frame', async () => {
    const { page, answered } = await openFrame();

    ask(page, rating);

    await waitFor(() => {
      expect(answered).toHaveBeenCalledWith({ kind: 'studio-ext-response', html: savedPage }, '*');
    });
    expect(received).toEqual([
      {
        method: 'POST',
        path: '/api/ext/hellopy/feedback',
        body: 'lab=a1&rating=4',
        contentType: 'application/x-www-form-urlencoded',
        site: null,
      },
    ]);
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('follows_a_link_inside_the_add_on_with_its_query', async () => {
    const { page, answered } = await openFrame();

    ask(page, { method: 'GET', path: '/api/ext/hellopy/results?names=shown', body: '' });

    await waitFor(() => {
      expect(answered).toHaveBeenCalledOnce();
    });
    expect(received.map(({ method, path }) => `${method} ${path}`)).toEqual(['GET /api/ext/hellopy/results?names=shown']);
  });

  it('ignores_a_message_that_did_not_come_from_its_frame', async () => {
    const { answered } = await openFrame();

    ask(window, rating);
    const stranger = document.createElement('iframe');
    document.body.append(stranger);
    if (stranger.contentWindow !== null) {
      ask(stranger.contentWindow, rating);
    }

    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(received).toEqual([]);
    expect(answered).not.toHaveBeenCalled();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    stranger.remove();
  });

  it.each([
    ['another add-on', { path: '/api/ext/notices/notices' }],
    ['a core route', { path: '/api/extensions/installations' }],
    ['a step up', { path: '/api/ext/hellopy/../notices/notices' }],
    ['an encoded step up', { path: '/api/ext/hellopy/%2e%2e/%2E%2E/admin' }],
    ['an encoded slash', { path: '/api/ext/hellopy/a%2f..%2f..%2fadmin' }],
    ['a backslash', { path: '/api/ext/hellopy/..\\notices' }],
    ['a step up split by a tab', { path: '/api/ext/hellopy/.\t./.\t./extensions/installations' }],
    ['a step up split by a newline', { path: '/api/ext/hellopy/.\n./.\n./extensions/installations' }],
    ['a full address', { path: 'https://elsewhere.example/api/ext/hellopy/feedback' }],
    ['a method forms cannot send', { method: 'DELETE' }],
    ['a body on a read', { method: 'GET' }],
    ['another body type', { contentType: 'application/json' }],
  ])('refuses_%s_and_sends_nothing', async (_, change) => {
    const { page, answered } = await openFrame();

    ask(page, { ...rating, ...change });

    expect(await screen.findByRole('alert')).toHaveTextContent(refusedMessage);
    expect(received).toEqual([]);
    expect(answered).not.toHaveBeenCalled();
  });

  it('shows_the_studio_refusal_in_plain_words_and_leaves_the_frame_alone', async () => {
    const { page, answered } = await openFrame();

    ask(page, { ...rating, path: '/api/ext/hellopy/refused' });

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Your account does not have the labs.publish permission this add-on page needs.',
    );
    expect(answered).not.toHaveBeenCalled();
  });
});
