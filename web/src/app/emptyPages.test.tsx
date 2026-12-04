import { screen, waitFor } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import openApiText from '../../api/openapi.json?raw';
import type { ShellNav } from '../api/client';
import { server } from '../mocks/server';
import { plugins } from '../plugins';
import { permissionLabels } from '../plugins/access/permissionLabels';
import { renderStudio } from '../test/renderStudio';

type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

const spec = JSON.parse(openApiText) as Json;

function field(value: Json | undefined, key: string): Json | undefined {
  return typeof value === 'object' && value !== null && !Array.isArray(value) ? value[key] : undefined;
}

function resolve(schema: Json | undefined): Json | undefined {
  const reference = field(schema, '$ref');
  if (typeof reference !== 'string') {
    return schema;
  }
  return resolve(reference.replace('#/', '').split('/').reduce<Json | undefined>(field, spec));
}

const formatted: Readonly<Record<string, string>> = {
  'date-time': '2026-12-01T00:00:00Z',
  date: '2026-12-01',
  uuid: '00000000-0000-0000-0000-000000000000',
};

function emptyString(format: Json | undefined): string {
  return typeof format === 'string' ? (formatted[format] ?? '') : '';
}

function emptiest(given: Json | undefined): Json {
  const schema = resolve(given);
  const choices = field(schema, 'oneOf') ?? field(schema, 'anyOf') ?? field(schema, 'allOf');
  if (Array.isArray(choices)) {
    return emptiest(choices[0]);
  }
  const values = field(schema, 'enum');
  if (Array.isArray(values)) {
    return values[0] ?? null;
  }
  const declared = field(schema, 'type');
  const types = Array.isArray(declared) ? declared : [declared];
  if (types.includes('null')) {
    return null;
  }
  if (types.includes('array')) {
    return [];
  }
  if (types.includes('boolean')) {
    return false;
  }
  if (types.includes('integer') || types.includes('number')) {
    return 0;
  }
  if (types.includes('string')) {
    return emptyString(field(schema, 'format'));
  }
  const properties = field(schema, 'properties');
  const required = field(schema, 'required');
  const answer: Record<string, Json> = {};
  if (Array.isArray(required)) {
    for (const name of required) {
      if (typeof name === 'string') {
        answer[name] = emptiest(field(properties, name));
      }
    }
  }
  return answer;
}

function matches(template: string, path: string) {
  const expected = template.split('/');
  const actual = path.split('/');
  return (
    expected.length === actual.length &&
    expected.every((part, index) => part === actual[index] || (part.startsWith('{') && part.endsWith('}')))
  );
}

function emptyAnswer(path: string): Json {
  const paths = field(spec, 'paths');
  const routes = typeof paths === 'object' && paths !== null && !Array.isArray(paths) ? Object.keys(paths) : [];
  const route = routes.find((known) => known === path) ?? routes.find((known) => matches(known, path));
  if (route === undefined) {
    return {};
  }
  const success = field(field(field(field(paths, route), 'get'), 'responses'), '200');
  return emptiest(field(field(field(success, 'content'), 'application/json'), 'schema'));
}

const everything = Object.keys(permissionLabels);

const adminNav: ShellNav = {
  person: { display_name: 'Lab Admin', roles: ['Admin'] },
  sections: [
    {
      title: 'Everything',
      entries: plugins.flatMap((plugin) =>
        plugin.nav.map((item) => ({ plugin: plugin.id, path: item.path, label: `${plugin.id} ${item.path}` })),
      ),
    },
  ],
};

const menuPaths = plugins.flatMap((plugin) => plugin.nav.map((item) => item.path));

function answerEverythingEmpty() {
  server.use(
    http.get('*/api/auth/me', () =>
      HttpResponse.json({
        id: '0190c4a2-1111-7000-8000-000000000001',
        display_name: 'Lab Admin',
        roles: ['Admin'],
        permissions: everything,
        everywhere: everything,
        labs: [],
        batches: [],
      }),
    ),
    http.get('*/api/*', ({ request }) => HttpResponse.json(emptyAnswer(new URL(request.url).pathname))),
  );
}

function spinners() {
  return screen.queryAllByRole('status').filter((status) => status.querySelector('.animate-spin') !== null).length;
}

describe('every menu page with nothing in it yet', () => {
  it.each(menuPaths)('%s opens without an error', async (path) => {
    answerEverythingEmpty();
    renderStudio({ plugins, nav: adminNav, path });

    await screen.findByRole('navigation', { name: 'Studio' });
    await waitFor(() => {
      expect(screen.getAllByRole('heading', { level: 1 }).length).toBeGreaterThan(0);
      expect(spinners()).toEqual(0);
    });

    expect(screen.queryByText('This page failed to load')).not.toBeInTheDocument();
    expect(screen.queryByText('There is no page at this address')).not.toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: 'You do not have access to this page' })).not.toBeInTheDocument();
    expect(screen.queryAllByRole('alert').map((alert) => alert.textContent)).toEqual([]);
  });
});
