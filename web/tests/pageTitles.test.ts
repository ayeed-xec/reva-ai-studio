import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { navPlaces } from '../src/shell/navMap';
import { sourceFiles, webRoot } from './sources';

interface PageSource {
  route: string;
  file: string;
}

function pagesOf(index: { path: string; text: string }): PageSource[] {
  const folder = index.path.replace(/\/index\.tsx$/, '');
  const modules = new Map(
    [...index.text.matchAll(/const (\w+) = lazy\(\(\) => import\(['"]\.\/([\w/]+)['"]\)\)/g)].map((match) => [
      match[1] ?? '',
      `${folder}/${match[2] ?? ''}.tsx`,
    ]),
  );
  return [...index.text.matchAll(/\{ path: ['"]([^'"]+)['"], element: <(\w+) \/> \}/g)].flatMap((match) => {
    const file = modules.get(match[2] ?? '');
    return file === undefined ? [] : [{ route: `/${match[1] ?? ''}`, file }];
  });
}

function headingOf(file: string) {
  const text = readFileSync(join(webRoot, file), 'utf8');
  return /<(?:PageHead|HolderDeskScreen)\s[^>]*?title="([^"]+)"/s.exec(text)?.[1];
}

const pages = sourceFiles(['src/plugins'], ['index.tsx']).flatMap(pagesOf);

describe('page titles', () => {
  it('names_every_menu_page_as_its_menu_link_does', () => {
    const mismatches = navPlaces.flatMap((place) => {
      const page = pages.find((candidate) => candidate.route === place.path);
      const heading = page === undefined ? undefined : headingOf(page.file);
      return heading === undefined || heading === place.label ? [] : [`${place.path}: "${heading}" is not "${place.label}"`];
    });

    expect(mismatches).toEqual([]);
  });

  it('finds_the_heading_of_most_menu_pages', () => {
    const found = navPlaces.filter((place) => {
      const page = pages.find((candidate) => candidate.route === place.path);
      return page !== undefined && headingOf(page.file) !== undefined;
    });

    expect(found.length).toBeGreaterThan(navPlaces.length / 2);
  });
});
