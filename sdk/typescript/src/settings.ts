export interface Settings {
  readonly hostUrl: string;
  readonly extensionUrl: string;
  readonly installationToken: string;
  readonly webhookSecrets: readonly string[];
  readonly port: number;
}

const VARIABLES = ['STUDIO_HOST_URL', 'STUDIO_EXTENSION_URL', 'STUDIO_INSTALLATION_TOKEN', 'STUDIO_WEBHOOK_SECRET', 'PORT'] as const;

function withoutTrailingSlash(url: string): string {
  return url.replace(/\/+$/, '');
}

export function settingsFromEnvironment(environment: Readonly<Record<string, string | undefined>> = process.env): Settings {
  const missing = VARIABLES.filter((name) => (environment[name] ?? '') === '');
  if (missing.length > 0) {
    throw new Error(`Set ${missing.join(', ')}; the admin console shows the values when it approves the installation.`);
  }
  const port = Number(environment.PORT);
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    throw new Error(`PORT is ${String(environment.PORT)}; set it to a port number between 1 and 65535.`);
  }
  return {
    hostUrl: withoutTrailingSlash(environment.STUDIO_HOST_URL ?? ''),
    extensionUrl: withoutTrailingSlash(environment.STUDIO_EXTENSION_URL ?? ''),
    installationToken: environment.STUDIO_INSTALLATION_TOKEN ?? '',
    webhookSecrets: (environment.STUDIO_WEBHOOK_SECRET ?? '').split(' ').filter((secret) => secret !== ''),
    port,
  };
}
