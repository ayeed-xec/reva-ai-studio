import { writeFile } from 'node:fs/promises';
import { hostSchemaFile, renderHostSchema } from './host-api.ts';

await writeFile(hostSchemaFile, await renderHostSchema());
