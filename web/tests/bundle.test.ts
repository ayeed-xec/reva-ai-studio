import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { build, type Manifest } from 'vite';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { sourceFiles, webRoot } from './sources';

let outDir = '';
let manifest: Manifest = {};

function staticallyLoaded(entry: string, seen = new Set<string>()): Set<string> {
  if (seen.has(entry)) {
    return seen;
  }
  seen.add(entry);
  for (const imported of manifest[entry]?.imports ?? []) {
    staticallyLoaded(imported, seen);
  }
  return seen;
}

beforeAll(async () => {
  outDir = await mkdtemp(join(tmpdir(), 'studio-bundle-'));
  await build({
    root: webRoot,
    configFile: join(webRoot, 'vite.config.ts'),
    mode: 'production',
    logLevel: 'silent',
    build: { outDir, emptyOutDir: true },
  });
  manifest = JSON.parse(await readFile(join(outDir, '.vite', 'manifest.json'), 'utf8')) as Manifest;
});

afterAll(async () => {
  await rm(outDir, { recursive: true, force: true });
});

describe('production bundle', () => {
  const retired = [
    'src/plugins/extensions/',
    'src/plugins/releases/',
    'src/plugins/people/GpuHoursPage.tsx',
    'src/plugins/people/EndorseHoursPage.tsx',
  ];
  const all = sourceFiles(['src/plugins'], ['Page.tsx']).map((file) => file.path);
  const pages = all.filter((page) => !retired.some((prefix) => page.startsWith(prefix)));

  it('ships_no_retired_page', () => {
    const retiredPages = all.filter((page) => !pages.includes(page));
    expect(retiredPages.length).toBeGreaterThan(0);
    expect(retiredPages.filter((page) => manifest[page] !== undefined)).toEqual([]);
  });

  it('emits_every_plugin_page_as_its_own_lazily_loaded_chunk', () => {
    expect(pages.length).toBeGreaterThan(0);
    for (const page of pages) {
      expect(manifest[page]?.isDynamicEntry, page).toBe(true);
    }
  });

  it('keeps_plugin_pages_out_of_what_the_first_load_downloads', () => {
    const firstLoad = staticallyLoaded('index.html');
    expect(pages.filter((page) => firstLoad.has(page))).toEqual([]);
  });

  it('carries_no_mock_api', () => {
    expect(Object.keys(manifest).filter((source) => source.startsWith('src/mocks/'))).toEqual([]);
  });
});
