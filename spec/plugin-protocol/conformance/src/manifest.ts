import { readFile } from 'node:fs/promises';
import { Ajv2020 } from 'ajv/dist/2020.js';
import type { Persona } from './tokens.ts';

export type Method = 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';

export interface Route {
  readonly method: Method;
  readonly path: string;
  readonly permission: string;
}

export interface Manifest {
  readonly protocol: 'v1';
  readonly id: string;
  readonly name: string;
  readonly version: string;
  readonly base_url: string;
  readonly permissions?: readonly { readonly name: string; readonly description: string; readonly personas: readonly Persona[] }[];
  readonly host_permissions?: readonly string[];
  readonly routes?: readonly Route[];
  readonly pages?: readonly { readonly path: string; readonly label: string; readonly element: string; readonly permission: string }[];
  readonly ui?: { readonly module: string };
  readonly webhook?: { readonly path: string; readonly events: readonly string[] };
  readonly callbacks?: readonly { readonly name: string; readonly path: string }[];
}

export type ManifestCheck =
  | { readonly manifest: Manifest; readonly problems: readonly string[] }
  | { readonly manifest: undefined; readonly problems: readonly string[] };

const schema = JSON.parse(await readFile(new URL('../../manifest.schema.json', import.meta.url), 'utf8')) as object;
const validate = new Ajv2020({ allErrors: true }).compile<Manifest>(schema);

export function checkManifest(document: unknown, servedFrom: string): ManifestCheck {
  if (!validate(document)) {
    const problems = (validate.errors ?? []).map(
      (error) => `${error.instancePath === '' ? 'the manifest' : error.instancePath} ${error.message ?? 'is invalid'}`,
    );
    return { manifest: undefined, problems };
  }
  return { manifest: document, problems: ruleProblems(document, servedFrom) };
}

function duplicates(values: readonly string[]): string[] {
  return [...new Set(values.filter((value, index) => values.indexOf(value) !== index))];
}

function ruleProblems(manifest: Manifest, servedFrom: string): string[] {
  const defined = (manifest.permissions ?? []).map((permission) => permission.name);
  const routes = manifest.routes ?? [];
  const pages = manifest.pages ?? [];
  const callbacks = manifest.callbacks ?? [];
  const fixedPaths = [
    ...(manifest.ui === undefined ? [] : [manifest.ui.module]),
    ...(manifest.webhook === undefined ? [] : [manifest.webhook.path]),
    ...callbacks.map((callback) => callback.path),
  ];
  const routePaths = [...new Set(routes.map((route) => route.path))];
  return [
    ...defined.filter((name) => !name.startsWith(`${manifest.id}.`)).map((name) => `permission ${name} does not start with ${manifest.id}.`),
    ...duplicates(defined).map((name) => `permission ${name} is defined twice`),
    ...routes.filter((route) => !defined.includes(route.permission)).map((route) => `route ${route.method} ${route.path} needs ${route.permission}, which the extension does not define`),
    ...pages.filter((page) => !defined.includes(page.permission)).map((page) => `page ${page.path} needs ${page.permission}, which the extension does not define`),
    ...duplicates(routes.map((route) => `${route.method} ${route.path}`)).map((route) => `route ${route} is declared twice`),
    ...duplicates(pages.map((page) => page.path)).map((path) => `page path ${path} is declared twice`),
    ...duplicates(pages.map((page) => page.element)).map((element) => `element ${element} is used by two pages`),
    ...duplicates(callbacks.map((callback) => callback.name)).map((name) => `callback ${name} is declared twice`),
    ...duplicates([...fixedPaths, ...routePaths]).map((path) => `path ${path} is used for more than one purpose`),
    ...[...fixedPaths, ...routePaths].filter((path) => path === '/plugin.json' || path === '/healthz').map((path) => `path ${path} is reserved by the protocol`),
    ...(manifest.base_url === servedFrom ? [] : [`base_url is ${manifest.base_url} but the manifest was served from ${servedFrom}`]),
  ];
}
