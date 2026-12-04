import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import type { components } from '../../api/schema';
import { r0StudentNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';

type AccessKey = components['schemas']['AccessKey'];

const path = '/access-keys';
const model = 'reva-student-chat';
const secret = 'studio-key-abc123';
const embedder = 'bge-small-en-v1.5';

function card(id: string, kind: 'chat' | 'embedding') {
  return { id, object: 'model', created: 0, owned_by: 'reva-ai-studio', kind };
}

const keysNav: ShellNav = {
  ...r0StudentNav,
  sections: r0StudentNav.sections.map((section) =>
    section.title === 'AI'
      ? { ...section, entries: [...section.entries, { plugin: 'gateway', path, label: 'Access keys' }] }
      : section,
  ),
};

const laptop: AccessKey = {
  id: '0196a5c0-0000-7000-8000-000000000001',
  name: 'My laptop',
  created_at: '2026-12-01T09:00:00Z',
  last_used_at: null,
  expires_at: '2027-03-01T09:00:00Z',
};

function serveKeys(initial: readonly AccessKey[]) {
  let keys = [...initial];
  const created: { name: string; lifetime_days: number }[] = [];
  const handlers = [
    http.get('*/api/gateway/v1/models', () =>
      HttpResponse.json({ object: 'list', data: [card(model, 'chat'), card(embedder, 'embedding')] }),
    ),
    http.get('*/api/gateway/access-keys', () => HttpResponse.json({ keys })),
    http.post('*/api/gateway/access-keys', async ({ request }) => {
      const body = (await request.json()) as { name: string; lifetime_days: number };
      created.push(body);
      const key: AccessKey = { ...laptop, id: '0196a5c0-0000-7000-8000-000000000002', name: body.name };
      keys = [key, ...keys];
      return HttpResponse.json({ ...key, secret }, { status: 201 });
    }),
    http.delete('*/api/gateway/access-keys/:id', ({ params }) => {
      keys = keys.filter((key) => key.id !== params.id);
      return new HttpResponse(null, { status: 204 });
    }),
  ];
  return { handlers, created };
}

function openPage() {
  return renderStudio({ plugins, nav: keysNav, path });
}

describe('access keys', () => {
  it('explains_what_a_key_is_for_and_offers_to_create_one_when_there_are_none', async () => {
    server.use(...serveKeys([]).handlers);

    const { user } = openPage();

    expect(await screen.findByText('You have no access keys yet')).toBeInTheDocument();
    expect(screen.getByText(/use the class model without signing in here/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Create an access key' }));
    expect(screen.getByRole('form', { name: 'Create an access key' })).toBeInTheDocument();
  });

  it('shows_the_new_key_once_with_examples_for_this_studio_and_the_class_model', async () => {
    const served = serveKeys([]);
    server.use(...served.handlers);
    const { user } = openPage();

    await user.click(await screen.findByRole('button', { name: 'Create an access key' }));
    await user.type(screen.getByRole('textbox', { name: 'Name' }), 'VS Code');
    await user.selectOptions(screen.getByRole('combobox', { name: 'How long should it work?' }), '180 days');
    await user.click(screen.getByRole('button', { name: 'Create access key' }));

    expect(await screen.findByText(/the only time the studio shows it/)).toBeInTheDocument();
    expect(served.created).toEqual([{ name: 'VS Code', lifetime_days: 180 }]);
    const ready = screen.getByRole('region', { name: 'Your access key "VS Code" is ready' });
    const python = within(ready).getByText(/from openai import OpenAI/);
    expect(python).toHaveTextContent(`base_url="${window.location.origin}/api/gateway/v1"`);
    expect(python).toHaveTextContent(`api_key="${secret}"`);
    expect(python).toHaveTextContent(`model="${model}"`);
    expect(screen.getByText(/curl /)).toHaveTextContent(`Authorization: Bearer ${secret}`);
    await user.click(screen.getByRole('button', { name: 'Copy the access key' }));
    expect(await navigator.clipboard.readText()).toBe(secret);

    await user.click(screen.getByRole('button', { name: 'I have copied my key' }));
    expect(screen.queryByText(secret)).not.toBeInTheDocument();
    expect(await screen.findByRole('table', { name: 'Your access keys' })).toHaveTextContent('VS Code');
  });

  it('lists_each_key_with_when_it_was_used_and_revokes_the_one_chosen', async () => {
    server.use(...serveKeys([laptop]).handlers);
    const { user } = openPage();

    const table = await screen.findByRole('table', { name: 'Your access keys' });
    expect(within(table).getByRole('cell', { name: 'Never used' })).toBeInTheDocument();
    await user.click(within(table).getByRole('button', { name: 'Revoke My laptop' }));

    expect(await screen.findByText(/Revoked "My laptop"/)).toBeInTheDocument();
    await waitFor(() => {
      expect(screen.getByText('You have no access keys yet')).toBeInTheDocument();
    });
  });

  it('shows_the_address_for_code_and_names_every_model_this_persons_keys_can_use', async () => {
    server.use(
      http.get('*/api/gateway/v1/models', () =>
        HttpResponse.json({
          object: 'list',
          data: [model, 'researcher-llm'].map((id) => card(id, 'chat')),
        }),
      ),
      ...serveKeys([laptop]).handlers,
    );
    const { user } = openPage();

    const reach = await screen.findByRole('region', { name: 'Where your key works' });
    expect(within(reach).getByText(`${window.location.origin}/api/gateway/v1`)).toBeInTheDocument();
    expect(reach).toHaveTextContent(`Your keys can use ${model} and researcher-llm.`);
    await user.click(within(reach).getByRole('button', { name: 'Copy the address for your code' }));
    expect(await navigator.clipboard.readText()).toBe(`${window.location.origin}/api/gateway/v1`);
  });

  it('says_when_no_model_is_running_for_this_person', async () => {
    server.use(
      http.get('*/api/gateway/v1/models', () => HttpResponse.json({ object: 'list', data: [] })),
      ...serveKeys([laptop]).handlers,
    );
    openPage();

    expect(await screen.findByText(/No model is running for you right now/)).toBeInTheDocument();
    const snippet = screen.getByRole('region', { name: 'Use embeddings in your notebook' });
    expect(snippet).toHaveTextContent('No embedding model is running for you right now.');
    expect(within(snippet).getByText(/client\.embeddings\.create/)).toHaveTextContent('model="EMBEDDING_MODEL_NAME"');
  });

  it('shows_how_to_use_embeddings_in_a_notebook_with_the_embedding_model_this_person_can_use', async () => {
    server.use(...serveKeys([laptop]).handlers);
    const { user } = openPage();

    const reach = await screen.findByRole('region', { name: 'Where your key works' });
    expect(reach).toHaveTextContent(`Your keys can use ${model} for chat, and ${embedder} for embeddings.`);
    const snippet = screen.getByRole('region', { name: 'Use embeddings in your notebook' });
    const python = within(snippet).getByText(/from openai import OpenAI/);
    expect(python).toHaveTextContent(`base_url="${window.location.origin}/api/gateway/v1"`);
    expect(python).toHaveTextContent('api_key="YOUR_ACCESS_KEY"');
    expect(python).toHaveTextContent('result = client.embeddings.create(');
    expect(python).toHaveTextContent(`model="${embedder}"`);
    expect(snippet).toHaveTextContent('Send up to 256 texts at a time');
    expect(snippet).not.toHaveTextContent('No embedding model is running');
    await user.click(within(snippet).getByRole('button', { name: 'Copy the python embeddings example' }));
    expect(await navigator.clipboard.readText()).toContain(`client.embeddings.create(\n    model="${embedder}",`);
  });

  it('says_what_to_do_when_the_five_key_limit_is_reached', async () => {
    const five = ['a', 'b', 'c', 'd', 'e'].map((name, index) => ({ ...laptop, id: `0196a5c0-0000-7000-8000-00000000010${String(index)}`, name }));
    server.use(...serveKeys(five).handlers);
    openPage();

    expect(await screen.findByText(/the most allowed. Revoke one you no longer use/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Create an access key' })).toBeDisabled();
  });
});
