# REVA AI Studio web app

The browser shell for REVA AI Studio: a top bar, a sidebar built from the server's `GET /api/shell/nav`, and pages contributed by plugins. Read `docs/ARCHITECTURE.md` section 4.5 and `docs/DESIGN.md` first.

## Commands

```bash
npm ci
```

```bash
npm run dev:mock
```

Serves the app with the API answered in the browser by the mock service worker in `src/mocks/`.

```bash
npm run dev
```

Serves the app and proxies `/api` to the studio host at `STUDIO_API_ORIGIN` (default `http://127.0.0.1:8787`).

```bash
npm run lint && npm run typecheck && npm test && npm run build
```

The gate. `npm test` runs the component tests in `src/` under jsdom and the repository tests in `tests/` under Node, which build the production bundle and check source structure.

```bash
npm run generate:api
```

Regenerates `src/api/schema.ts` from `api/openapi.json`. A test fails when the two disagree.

## Adding a plugin's pages

1. Create `src/plugins/<id>/` with an `index.tsx` that exports a `StudioPlugin` and one `*Page.tsx` module per page, each loaded with `React.lazy`.
2. Add the manifest to the list in `src/plugins/index.ts`.

The shell shows a link only when the server's navigation has an entry with the same plugin id and path as an item in the manifest's `nav`. A plugin with no server entry for the signed-in person is answered with the access-denied state and its pages are never downloaded.

3. Give the page a place in `src/shell/navMap.ts`: the group it belongs to, a plain name, and, for pages that belong together, a family that joins them under one menu link with tabs. A path with no place keeps the server's section and label. `docs/guides/NAVIGATION.md` shows the map for each role.

## Rules the tests enforce

- No comments in TypeScript source.
- No colour outside the tokens in `src/ui/theme.css`; Tailwind's default palette, radii and shadows are removed there.
- Only `src/plugins/index.ts` imports a plugin folder, and plugin folders do not import each other.
- Every plugin page is its own chunk, absent from the first load, and the production bundle carries no mock API.
