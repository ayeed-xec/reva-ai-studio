import { afterEach, describe, expect, it, vi } from 'vitest';

interface NodeProcess {
  cwd: () => string;
  getBuiltinModule: (name: 'node:fs') => { readFileSync: (path: string, encoding: 'utf8') => string };
}

const { process } = globalThis as unknown as { process: NodeProcess };
const frameScript = process.getBuiltinModule('node:fs').readFileSync(`${process.cwd()}/../sdk/rust/src/bridge.js`, 'utf8');
const savedPage = '<main><p role="status">Thank you. Your feedback is saved.</p></main>';

afterEach(() => {
  vi.restoreAllMocks();
});

describe('the frame script the SDK puts in every page', () => {
  function framedPage(markup: string) {
    const frame = document.createElement('iframe');
    document.body.append(frame);
    const page = frame.contentWindow as (Window & { eval: (code: string) => unknown }) | null;
    if (page === null) {
      throw new Error('the frame has no window');
    }
    page.document.head.innerHTML = '<base href="http://localhost:3000/api/ext/hellopy/feedback">';
    page.document.body.innerHTML = markup;
    page.eval(frameScript);
    const asked = vi.spyOn(page.parent, 'postMessage').mockImplementation(() => undefined);
    return { frame, page, asked };
  }

  it('turns_a_form_post_into_a_request_to_the_shell', () => {
    const { frame, page, asked } = framedPage(
      '<form method="post" action="feedback"><input name="lab" value="a1"><input name="comment" value="Clear &amp; short"><button>Send</button></form>',
    );

    page.document.querySelector('button')?.click();

    expect(asked).toHaveBeenCalledWith(
      {
        kind: 'studio-ext-request',
        method: 'POST',
        path: '/api/ext/hellopy/feedback',
        body: 'lab=a1&comment=Clear+%26+short',
        contentType: 'application/x-www-form-urlencoded',
      },
      '*',
    );
    frame.remove();
  });

  it('turns_a_link_inside_the_add_on_into_a_read', () => {
    const { frame, page, asked } = framedPage('<a id="inside" href="results?names=shown">Show names</a>');

    page.document.getElementById('inside')?.click();

    expect(asked).toHaveBeenCalledOnce();
    expect(asked).toHaveBeenCalledWith(
      expect.objectContaining({ method: 'GET', path: '/api/ext/hellopy/results?names=shown', body: '' }),
      '*',
    );
    frame.remove();
  });

  it.each([
    ['another website', 'https://meet.example/room-204'],
    ['a studio page outside the add-on', '/labs'],
    ['another add-on', '/api/ext/notices/notices'],
  ])('opens_a_link_to_%s_in_a_new_tab_and_never_in_the_frame', (_, href) => {
    const { frame, page, asked } = framedPage(`<a id="outside" href="${href}">Join</a>`);
    const link = page.document.getElementById('outside');
    let opened: { target: string; rel: string } | undefined;
    link?.addEventListener('click', (event) => {
      event.preventDefault();
    });
    page.document.addEventListener('click', () => {
      opened = { target: link?.getAttribute('target') ?? '', rel: link?.getAttribute('rel') ?? '' };
    });

    link?.click();

    expect(opened).toEqual({ target: '_blank', rel: 'noopener noreferrer' });
    expect(asked).not.toHaveBeenCalled();
    frame.remove();
  });

  it('stops_a_form_that_posts_outside_the_add_on_and_lets_the_shell_say_why', () => {
    const { frame, page, asked } = framedPage(
      '<form method="post" action="https://elsewhere.example/collect"><input name="secret" value="x"><button>Send</button></form>',
    );
    let left = true;
    page.document.addEventListener('submit', (event) => {
      left = !event.defaultPrevented;
    });

    page.document.querySelector('button')?.click();

    expect(left).toBe(false);
    expect(asked).toHaveBeenCalledWith(
      expect.objectContaining({ method: 'POST', path: 'https://elsewhere.example/collect', body: '' }),
      '*',
    );
    frame.remove();
  });

  it('shows_the_answer_page_only_when_the_shell_sends_it', () => {
    const { frame, page } = framedPage('<p>Before</p>');

    page.dispatchEvent(
      new MessageEvent('message', { source: page, data: { kind: 'studio-ext-response', html: '<p>Forged</p>' } }),
    );
    expect(page.document.body.textContent).toBe('Before');
    page.dispatchEvent(new MessageEvent('message', { source: page.parent, data: { kind: 'studio-ext-response', html: savedPage } }));

    expect(page.document.body.textContent).toBe('Thank you. Your feedback is saved.');
    frame.remove();
  });

  it('keeps_forms_working_on_the_answer_page_without_sending_twice', () => {
    const { frame, page, asked } = framedPage('<p>Before</p>');
    const answer = `<base href="http://localhost:3000/api/ext/hellopy/feedback"><script>${frameScript}</script><form method="post" action="remove"><button>Remove</button></form>`;

    page.dispatchEvent(new MessageEvent('message', { source: page.parent, data: { kind: 'studio-ext-response', html: answer } }));
    page.document.querySelector('button')?.click();

    expect(asked).toHaveBeenCalledOnce();
    expect(asked).toHaveBeenCalledWith(expect.objectContaining({ method: 'POST', path: '/api/ext/hellopy/remove' }), '*');
    frame.remove();
  });
});
