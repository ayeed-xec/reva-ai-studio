import { readdirSync, readFileSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

export const webRoot = fileURLToPath(new URL('..', import.meta.url));

export interface SourceFile {
  path: string;
  text: string;
}

function walk(directory: string): string[] {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const full = join(directory, entry.name);
    return entry.isDirectory() ? walk(full) : [full];
  });
}

export function sourceFiles(directories: readonly string[], extensions: readonly string[]): SourceFile[] {
  return directories
    .flatMap((directory) => walk(join(webRoot, directory)))
    .filter((file) => extensions.some((extension) => file.endsWith(extension)))
    .map((file) => ({ path: relative(webRoot, file).split(sep).join('/'), text: readFileSync(file, 'utf8') }));
}
