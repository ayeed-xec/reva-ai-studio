import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';
import { apiTypesFile, renderApiTypes } from '../scripts/api-types.ts';

describe('generated API types', () => {
  it('match_the_openapi_document', async () => {
    expect(await readFile(apiTypesFile, 'utf8')).toBe(await renderApiTypes());
  });
});
