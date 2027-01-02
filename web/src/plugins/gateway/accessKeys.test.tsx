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
type AccessKeyGuide = components['schemas']['AccessKeyGuide'];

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
  usage: { requests: 0, refused: 0, input_tokens: 0, output_tokens: 0 },
};

const servedAt = 'https://studio.example.edu/api/gateway/v1';

const guide: AccessKeyGuide = {
  base_url: servedAt,
  keys_per_person: 5,
  default_lifetime_days: 90,
  max_lifetime_days: 180,
  requests_per_minute: 60,
  role: 'Student',
  daily_tokens: null,
  used_today: 0,
  resets_at: '2026-12-05T18:30:00Z',
};

function serveGuide(change: Partial<AccessKeyGuide> = {}) {
  return http.get('*/api/gateway/access-keys/guide', () => HttpResponse.json({ ...guide, ...change }));
}

function serveKeys(initial: readonly AccessKey[]) {
  let keys = [...initial];
  const created: { name: string; lifetime_days?: number; expires_on?: string }[] = [];
  const handlers = [
    http.get('*/api/gateway/v1/models', () =>
      HttpResponse.json({ object: 'list', data: [card(model, 'chat'), card(embedder, 'embedding')] }),
    ),
    http.get('*/api/gateway/access-keys', () => HttpResponse.json({ keys })),
    http.post('*/api/gateway/access-keys', async ({ request }) => {
      const body = (await request.json()) as { name: string; lifetime_days?: number; expires_on?: string };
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
    await user.click(within(snippet).getByText('Show the Python example'));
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

  it('shows_how_many_requests_and_tokens_each_key_has_used', async () => {
    const busy: AccessKey = {
      ...laptop,
      last_used_at: '2026-12-04T09:00:00Z',
      usage: { requests: 1240, refused: 3, input_tokens: 150_000, output_tokens: 50_000 },
    };
    server.use(...serveKeys([busy]).handlers);
    openPage();

    const table = await screen.findByRole('table', { name: 'Your access keys' });
    expect(within(table).getByRole('columnheader', { name: 'Tokens used' })).toBeInTheDocument();
    expect(within(table).getByText('1,240 requests (3 refused)')).toBeInTheDocument();
    expect(within(table).getByText('2,00,000')).toBeInTheDocument();
    expect(within(table).getByRole('cell', { name: '4 Dec 2026' })).toBeInTheDocument();
  });

  it('offers_only_the_lifetimes_the_rules_allow_and_starts_on_the_usual_one', async () => {
    const served = serveKeys([]);
    server.use(...served.handlers, serveGuide({ default_lifetime_days: 14, max_lifetime_days: 60 }));
    const { user } = openPage();

    await user.click(await screen.findByRole('button', { name: 'Create an access key' }));
    const lifetime = screen.getByRole('combobox', { name: 'How long should it work?' });
    expect(within(lifetime).getAllByRole('option').map((option) => option.textContent)).toEqual([
      '14 days (recommended)',
      '30 days',
      '60 days',
      'Until a date I choose',
    ]);
    await user.type(screen.getByRole('textbox', { name: 'Name' }), 'Lab laptop');
    await user.click(screen.getByRole('button', { name: 'Create access key' }));

    expect(await screen.findByText(/the only time the studio shows it/)).toBeInTheDocument();
    expect(served.created).toEqual([{ name: 'Lab laptop', lifetime_days: 14 }]);
  });

  it('creates_a_key_that_works_until_a_chosen_date_and_refuses_a_date_too_far_ahead', async () => {
    const served = serveKeys([]);
    server.use(...served.handlers, serveGuide());
    const { user } = openPage();

    await user.click(await screen.findByRole('button', { name: 'Create an access key' }));
    await user.type(screen.getByRole('textbox', { name: 'Name' }), 'Project demo');
    await user.selectOptions(screen.getByRole('combobox', { name: 'How long should it work?' }), 'Until a date I choose');
    const day = screen.getByLabelText('Last day it works');
    const tooFar = new Date(Date.now() + 400 * 24 * 60 * 60 * 1000).toISOString().slice(0, 10);
    await user.clear(day);
    await user.type(day, tooFar);
    expect(screen.getByText(/A key lasts at most 180 days\./)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Create access key' })).toBeDisabled();

    const soon = new Date(Date.now() + 10 * 24 * 60 * 60 * 1000).toISOString().slice(0, 10);
    await user.clear(day);
    await user.type(day, soon);
    await user.click(screen.getByRole('button', { name: 'Create access key' }));

    expect(await screen.findByText(/the only time the studio shows it/)).toBeInTheDocument();
    expect(served.created).toEqual([{ name: 'Project demo', expires_on: soon }]);
  });

  it('follows_the_key_limit_an_administrator_set', async () => {
    const two = ['a', 'b'].map((name, index) => ({ ...laptop, id: `0196a5c0-0000-7000-8000-00000000020${String(index)}`, name }));
    server.use(...serveKeys(two).handlers, serveGuide({ keys_per_person: 2 }));
    openPage();

    expect(await screen.findByText(/You have 2 access keys, the most allowed/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Create an access key' })).toBeDisabled();
  });

  it('shows_the_reason_when_the_studio_refuses_to_create_a_key', async () => {
    server.use(
      http.post('*/api/gateway/access-keys', () =>
        HttpResponse.json(
          { code: 'too_many_access_keys', message: 'You already have 5 access keys, the most allowed.' },
          { status: 409 },
        ),
      ),
      ...serveKeys([laptop]).handlers,
    );
    const { user } = openPage();

    await user.click(await screen.findByRole('button', { name: 'Create an access key' }));
    await user.type(screen.getByRole('textbox', { name: 'Name' }), 'One more');
    await user.click(screen.getByRole('button', { name: 'Create access key' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('You already have 5 access keys, the most allowed.');
  });
});

describe('developer setup guide', () => {
  it('gives_an_opencode_configuration_with_the_served_address_and_every_chat_model', async () => {
    server.use(
      http.get('*/api/gateway/v1/models', () =>
        HttpResponse.json({
          object: 'list',
          data: [card(model, 'chat'), card('researcher-llm', 'chat'), card(embedder, 'embedding')],
        }),
      ),
      ...serveKeys([laptop]).handlers,
      serveGuide(),
    );
    const { user } = openPage();

    const setup = await screen.findByRole('region', { name: 'Set up your coding tools' });
    expect(setup).toHaveTextContent('Save this as ~/.config/opencode/opencode.json.');
    await user.click(within(setup).getByRole('button', { name: 'Copy the opencode configuration' }));
    const config = JSON.parse(await navigator.clipboard.readText()) as {
      provider: { reva: { npm: string; options: { baseURL: string; apiKey: string }; models: Record<string, unknown> } };
      model: string;
    };
    expect(config.provider.reva.npm).toBe('@ai-sdk/openai-compatible');
    expect(config.provider.reva.options).toEqual({ baseURL: servedAt, apiKey: '{env:REVA_API_KEY}' });
    expect(Object.keys(config.provider.reva.models)).toEqual([model, 'researcher-llm']);
    expect(config.model).toBe(`reva/${model}`);
    await user.click(within(setup).getByRole('button', { name: 'Copy the line for your terminal' }));
    expect(await navigator.clipboard.readText()).toBe('export REVA_API_KEY="YOUR_ACCESS_KEY"\n');
    expect(screen.getByRole('region', { name: 'Where your key works' })).toHaveTextContent(servedAt);
    expect(document.body).not.toHaveTextContent(window.location.origin);
  });

  it('gives_curl_python_and_other_tool_settings_that_read_the_key_from_a_variable', async () => {
    server.use(...serveKeys([laptop]).handlers, serveGuide());
    const { user } = openPage();

    const setup = await screen.findByRole('region', { name: 'Set up your coding tools' });
    await user.click(within(setup).getByRole('tab', { name: 'curl' }));
    await user.click(within(setup).getByRole('button', { name: 'Copy the curl example' }));
    const curl = await navigator.clipboard.readText();
    expect(curl).toContain(`curl ${servedAt}/models \\\n  -H "Authorization: Bearer $REVA_API_KEY"`);
    expect(curl).toContain(`curl ${servedAt}/chat/completions`);
    expect(curl).toContain(`"model": "${model}"`);

    await user.click(within(setup).getByRole('tab', { name: 'Python' }));
    await user.click(within(setup).getByRole('button', { name: 'Copy the python example' }));
    const python = await navigator.clipboard.readText();
    expect(python).toContain(`base_url="${servedAt}"`);
    expect(python).toContain('api_key=os.environ["REVA_API_KEY"]');
    expect(python).toContain(`model="${model}"`);

    await user.click(within(setup).getByRole('tab', { name: 'Cline, Continue and other tools' }));
    expect(setup).toHaveTextContent('choose the provider called OpenAI Compatible');
    await user.click(within(setup).getByRole('button', { name: 'Copy the base url' }));
    expect(await navigator.clipboard.readText()).toBe(servedAt);
    await user.click(within(setup).getByRole('button', { name: 'Copy the model id' }));
    expect(await navigator.clipboard.readText()).toBe(model);
  });

  it('gives_claude_compatible_tools_the_gateway_address_without_v1_and_the_key_in_x_api_key', async () => {
    server.use(...serveKeys([laptop]).handlers, serveGuide());
    const { user } = openPage();
    const anthropicBase = servedAt.replace(/\/v1$/, '');

    const setup = await screen.findByRole('region', { name: 'Set up your coding tools' });
    await user.click(within(setup).getByRole('tab', { name: 'Claude-compatible tools' }));
    expect(setup).toHaveTextContent('the key goes in the x-api-key header');
    await user.click(within(setup).getByRole('button', { name: 'Copy the anthropic base url' }));
    expect(await navigator.clipboard.readText()).toBe(anthropicBase);
    await user.click(within(setup).getByRole('button', { name: 'Copy the variables for claude-compatible tools' }));
    const variables = await navigator.clipboard.readText();
    expect(variables).toContain(`export ANTHROPIC_BASE_URL="${anthropicBase}"`);
    expect(variables).toContain('export ANTHROPIC_API_KEY="$REVA_API_KEY"');
    expect(variables).toContain(`export ANTHROPIC_MODEL="${model}"`);
    await user.click(within(setup).getByRole('button', { name: 'Copy the anthropic curl example' }));
    const curl = await navigator.clipboard.readText();
    expect(curl).toContain(`curl ${anthropicBase}/v1/messages`);
    expect(curl).toContain('-H "x-api-key: $REVA_API_KEY"');
    expect(curl).toContain('-H "anthropic-version: 2023-06-01"');
    await user.click(within(setup).getByRole('button', { name: 'Copy the anthropic python example' }));
    const python = await navigator.clipboard.readText();
    expect(python).toContain(`base_url="${anthropicBase}"`);
    expect(python).toContain('client.messages.create(');
    expect(python).toContain(`model="${model}"`);
  });

  it('never_puts_a_real_key_into_the_setup_guide', async () => {
    server.use(...serveKeys([]).handlers, serveGuide());
    const { user } = openPage();

    await user.click(await screen.findByRole('button', { name: 'Create an access key' }));
    await user.type(screen.getByRole('textbox', { name: 'Name' }), 'VS Code');
    await user.click(screen.getByRole('button', { name: 'Create access key' }));

    const ready = await screen.findByRole('region', { name: 'Your access key "VS Code" is ready' });
    await user.click(within(ready).getByRole('button', { name: 'Copy the line for your terminal' }));
    expect(await navigator.clipboard.readText()).toBe(`export REVA_API_KEY="${secret}"\n`);
    const setup = screen.getByRole('region', { name: 'Set up your coding tools' });
    expect(setup).not.toHaveTextContent(secret);
    for (const tab of ['curl', 'Python', 'Cline, Continue and other tools', 'Claude-compatible tools', 'opencode']) {
      await user.click(within(setup).getByRole('tab', { name: tab }));
      expect(setup).not.toHaveTextContent(secret);
      expect(screen.getByRole('region', { name: 'Use embeddings in your notebook' })).not.toHaveTextContent(secret);
    }

    await user.click(within(ready).getByRole('button', { name: 'I have copied my key' }));
    await screen.findByRole('table', { name: 'Your access keys' });
    expect(document.body).not.toHaveTextContent(secret);
    expect(screen.getByRole('region', { name: 'Set up your coding tools' })).toHaveTextContent('YOUR_ACCESS_KEY');
  });

  it('says_that_mcp_servers_and_skills_run_inside_the_coding_tool', async () => {
    server.use(...serveKeys([laptop]).handlers, serveGuide());
    openPage();

    const setup = await screen.findByRole('region', { name: 'Set up your coding tools' });
    expect(setup).toHaveTextContent(
      'MCP servers, skills and agents run inside your coding tool on your own computer, not in the studio.',
    );
    expect(setup).toHaveTextContent('the studio only answers the model requests they send with your key.');
  });

  it('names_the_placeholder_model_when_no_chat_model_is_running', async () => {
    server.use(
      http.get('*/api/gateway/v1/models', () => HttpResponse.json({ object: 'list', data: [] })),
      ...serveKeys([laptop]).handlers,
      serveGuide(),
    );
    const { user } = openPage();

    const setup = await screen.findByRole('region', { name: 'Set up your coding tools' });
    expect(setup).toHaveTextContent('No chat model is running for you right now, so the examples say MODEL_NAME.');
    await user.click(within(setup).getByRole('button', { name: 'Copy the opencode configuration' }));
    expect(await navigator.clipboard.readText()).toContain('"model": "reva/MODEL_NAME"');
  });

  it('tells_a_person_the_pace_and_daily_budget_their_keys_have', async () => {
    server.use(
      ...serveKeys([laptop]).handlers,
      serveGuide({ requests_per_minute: 30, daily_tokens: 200_000, used_today: 12_500, role: 'Student' }),
    );
    openPage();

    const setup = await screen.findByRole('region', { name: 'Set up your coding tools' });
    expect(setup).toHaveTextContent('Each key may send up to 30 requests a minute.');
    expect(setup).toHaveTextContent(
      'Your role, Student, may use up to 2,00,000 tokens a day through access keys; you have used 12,500 so far today.',
    );
    expect(setup).toHaveTextContent('The count starts again on 6 Dec 2026, 00:00.');
  });

  it('uses_this_address_when_the_studio_has_not_been_told_its_own', async () => {
    server.use(...serveKeys([laptop]).handlers, serveGuide({ base_url: null }));
    const { user } = openPage();

    const setup = await screen.findByRole('region', { name: 'Set up your coding tools' });
    await user.click(within(setup).getByRole('button', { name: 'Copy the opencode configuration' }));
    expect(await navigator.clipboard.readText()).toContain(`"baseURL": "${window.location.origin}/api/gateway/v1"`);
  });
});
