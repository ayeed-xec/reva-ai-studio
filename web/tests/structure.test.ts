import { posix } from 'node:path';
import ts from 'typescript';
import { describe, expect, it } from 'vitest';
import { sourceFiles, type SourceFile } from './sources';

const typescriptSources = sourceFiles(['src', 'scripts', 'tests'], ['.ts', '.tsx']).concat(
  sourceFiles(['.'], ['vite.config.ts']).filter((file) => file.path === 'vite.config.ts'),
);
const styledSources = sourceFiles(['src'], ['.ts', '.tsx', '.css']).filter((file) => file.path !== 'src/ui/theme.css');

function commentsIn(file: SourceFile) {
  const source = ts.createSourceFile(file.path, file.text, ts.ScriptTarget.Latest, true);
  const found = new Set<number>();
  function visit(node: ts.Node) {
    const ranges = [
      ...(ts.getLeadingCommentRanges(file.text, node.pos) ?? []),
      ...(ts.getTrailingCommentRanges(file.text, node.end) ?? []),
    ];
    for (const range of ranges) {
      found.add(range.pos);
    }
    node.getChildren(source).forEach(visit);
  }
  visit(source);
  return [...found].map((position) => `${file.path}:${String(source.getLineAndCharacterOfPosition(position).line + 1)}`);
}

function importsOf(file: SourceFile) {
  const source = ts.createSourceFile(file.path, file.text, ts.ScriptTarget.Latest, true);
  const specifiers: string[] = [];
  function visit(node: ts.Node) {
    if ((ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) && node.moduleSpecifier !== undefined) {
      specifiers.push((node.moduleSpecifier as ts.StringLiteral).text);
    }
    if (ts.isCallExpression(node) && node.expression.kind === ts.SyntaxKind.ImportKeyword) {
      const [argument] = node.arguments;
      if (argument !== undefined && ts.isStringLiteral(argument)) {
        specifiers.push(argument.text);
      }
    }
    ts.forEachChild(node, visit);
  }
  visit(source);
  return specifiers
    .filter((specifier) => specifier.startsWith('.'))
    .map((specifier) => posix.normalize(posix.join(posix.dirname(file.path), specifier)));
}

function pluginFolderOf(path: string) {
  const match = new RegExp('^src/plugins/([^/]+)/').exec(path);
  return match?.[1];
}

describe('source structure', () => {
  it('has_no_comments', () => {
    expect(typescriptSources.flatMap(commentsIn)).toEqual([]);
  });

  it('uses_no_colour_outside_the_design_tokens', () => {
    const colourLiteral = /#(?:[0-9a-f]{8}|[0-9a-f]{6}|[0-9a-f]{3,4})\b|\b(?:rgba?|hsla?|oklch|oklab)\(/i;
    expect(styledSources.filter((file) => colourLiteral.test(file.text)).map((file) => file.path)).toEqual([]);
  });

  it('lists_plugins_only_in_plugins_index', () => {
    const crossings = sourceFiles(['src'], ['.ts', '.tsx'])
      .filter((file) => !file.path.endsWith('.test.ts') && !file.path.endsWith('.test.tsx'))
      .flatMap((file) =>
        importsOf(file)
          .filter((target) => {
            const targetPlugin = pluginFolderOf(`${target}/`);
            return targetPlugin !== undefined && targetPlugin !== pluginFolderOf(file.path);
          })
          .map((target) => `${file.path} -> ${target}`),
      )
      .filter((crossing) => !crossing.startsWith('src/plugins/index.ts -> '));
    expect(crossings).toEqual([]);
  });

  it('keeps_plugin_folders_independent_of_each_other', () => {
    const crossings = sourceFiles(['src/plugins'], ['.ts', '.tsx']).flatMap((file) => {
      const owner = pluginFolderOf(file.path);
      return importsOf(file)
        .filter((target) => target.startsWith('src/plugins/') && pluginFolderOf(`${target}/`) !== owner)
        .map((target) => `${file.path} -> ${target}`);
    });
    expect(crossings.filter((crossing) => !crossing.startsWith('src/plugins/index.ts'))).toEqual([]);
  });
});
