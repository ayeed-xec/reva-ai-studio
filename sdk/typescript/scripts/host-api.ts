import openapiTS, { astToString } from 'openapi-typescript';
import ts from 'typescript';

export const hostApiDocument = new URL('../../../spec/plugin-protocol/host-api.openapi.json', import.meta.url);
export const hostSchemaFile = new URL('../src/hostSchema.ts', import.meta.url);

export async function renderHostSchema(): Promise<string> {
  const generated = astToString(await openapiTS(hostApiDocument));
  const source = ts.createSourceFile('hostSchema.ts', generated, ts.ScriptTarget.Latest);
  return ts.createPrinter({ removeComments: true }).printFile(source);
}
