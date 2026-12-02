export type Method = "GET" | "POST" | "PUT" | "PATCH" | "DELETE";

export interface Manifest {
  protocol: "v1";
  id: string;
  name: string;
  version: string;
  base_url: string;
  permissions: string[];
  pages?: { path: string; label: string; section: string; permission: string }[];
  routes?: { method: Method; path: string; permission: string }[];
  events?: { event: string; path: string }[];
  schedules?: { name: string; cron: string; path: string }[];
}

export function pathPattern(template: string): RegExp {
  const parts = template.split(/\{([a-z_][a-z0-9_]*)\}/);
  const source = parts
    .map((part, index) => (index % 2 === 0 ? part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") : `(?<${part}>[^/]+)`))
    .join("");
  return new RegExp(`^${source}$`);
}
