import type { Persona } from './tokens.ts';

export type Method = 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';

export interface PermissionDefinition {
  readonly name: string;
  readonly description: string;
  readonly personas: readonly Persona[];
}

export interface RouteDeclaration {
  readonly method: Method;
  readonly path: string;
  readonly permission: string;
}

export interface Page {
  readonly path: string;
  readonly label: string;
  readonly element: string;
  readonly permission: string;
}

export interface Manifest {
  readonly protocol: 'v1';
  readonly id: string;
  readonly name: string;
  readonly version: string;
  readonly base_url: string;
  readonly description?: string;
  readonly permissions: readonly PermissionDefinition[];
  readonly host_permissions: readonly string[];
  readonly routes: readonly RouteDeclaration[];
  readonly pages?: readonly Page[];
  readonly ui?: { readonly module: string };
  readonly webhook?: { readonly path: string; readonly events: readonly string[] };
  readonly callbacks: readonly { readonly name: string; readonly path: string }[];
}
