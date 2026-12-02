import openapiTS, { astToString } from 'openapi-typescript';
import ts from 'typescript';

export const openApiDocument = new URL('../api/openapi.json', import.meta.url);
export const apiTypesFile = new URL('../src/api/schema.ts', import.meta.url);

export async function renderApiTypes(): Promise<string> {
  const generated = astToString(await openapiTS(openApiDocument));
  const source = ts.createSourceFile('schema.ts', generated, ts.ScriptTarget.Latest);
  return ts.createPrinter({ removeComments: true }).printFile(source);
}
