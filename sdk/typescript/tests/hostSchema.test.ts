import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';
import { hostSchemaFile, renderHostSchema } from '../scripts/host-api.ts';

describe('generated host API types', () => {
  it('match_the_host_api_document', async () => {
    expect(await readFile(hostSchemaFile, 'utf8')).toBe(await renderHostSchema());
  });
});
