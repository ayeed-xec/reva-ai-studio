import { describe, expect, it } from 'vitest';
import { checkManifest } from '../src/manifest.ts';

const SERVED_FROM = 'http://127.0.0.1:8000';

function manifest(overrides: Readonly<Record<string, unknown>> = {}): Readonly<Record<string, unknown>> {
  return {
    protocol: 'v1',
    id: 'lab-feedback',
    name: 'Lab feedback',
    version: '1.0.0',
    base_url: SERVED_FROM,
    permissions: [{ name: 'lab-feedback.view', description: 'See feedback', personas: ['faculty'] }],
    routes: [{ method: 'GET', path: '/summary', permission: 'lab-feedback.view' }],
    pages: [{ path: 'summary', label: 'Feedback', element: 'lab-feedback-summary', permission: 'lab-feedback.view' }],
    ui: { module: '/ui/summary.js' },
    webhook: { path: '/webhooks/studio', events: ['labs.lab_published'] },
    ...overrides,
  };
}

describe('checkManifest', () => {
  it('accepts_a_manifest_that_follows_every_rule', () => {
    expect(checkManifest(manifest(), SERVED_FROM).problems).toEqual([]);
  });

  it('refuses_another_protocol_version', () => {
    const result = checkManifest(manifest({ protocol: 'v2' }), SERVED_FROM);

    expect(result.manifest).toBeUndefined();
    expect(result.problems.join()).toContain('/protocol');
  });

  it('refuses_pages_without_a_module', () => {
    const withoutModule = Object.fromEntries(Object.entries(manifest()).filter(([key]) => key !== 'ui'));

    expect(checkManifest(withoutModule, SERVED_FROM).manifest).toBeUndefined();
  });

  it('names_a_permission_outside_the_extension_namespace', () => {
    const permissions = [
      { name: 'lab-feedback.view', description: 'See feedback', personas: ['faculty'] },
      { name: 'labs.publish', description: 'Publish labs', personas: ['faculty'] },
    ];

    expect(checkManifest(manifest({ permissions }), SERVED_FROM).problems).toEqual([
      'permission labs.publish does not start with lab-feedback.',
    ]);
  });

  it('names_a_route_whose_permission_is_not_defined', () => {
    const routes = [{ method: 'POST', path: '/responses', permission: 'lab-feedback.respond' }];

    expect(checkManifest(manifest({ routes }), SERVED_FROM).problems).toEqual([
      'route POST /responses needs lab-feedback.respond, which the extension does not define',
    ]);
  });

  it('names_a_path_used_for_a_route_and_the_webhook', () => {
    const routes = [{ method: 'POST', path: '/webhooks/studio', permission: 'lab-feedback.view' }];

    expect(checkManifest(manifest({ routes }), SERVED_FROM).problems).toEqual([
      'path /webhooks/studio is used for more than one purpose',
    ]);
  });

  it('allows_one_path_with_two_methods', () => {
    const routes = [
      { method: 'GET', path: '/summary', permission: 'lab-feedback.view' },
      { method: 'DELETE', path: '/summary', permission: 'lab-feedback.view' },
    ];

    expect(checkManifest(manifest({ routes }), SERVED_FROM).problems).toEqual([]);
  });

  it('names_a_reserved_path', () => {
    const routes = [{ method: 'GET', path: '/healthz', permission: 'lab-feedback.view' }];

    expect(checkManifest(manifest({ routes }), SERVED_FROM).problems).toEqual(['path /healthz is reserved by the protocol']);
  });

  it('names_a_base_url_that_differs_from_where_the_manifest_was_served', () => {
    expect(checkManifest(manifest({ base_url: 'https://feedback.example.test' }), SERVED_FROM).problems).toEqual([
      'base_url is https://feedback.example.test but the manifest was served from http://127.0.0.1:8000',
    ]);
  });
});
