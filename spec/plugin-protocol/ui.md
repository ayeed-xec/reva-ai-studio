# Pages

An extension adds pages to the web app by shipping one ES module that defines a custom element per page. The shell owns the navigation, the page frame and sign-in; the element owns the page body.

## Loading

1. The shell lists each page in the navigation for callers who hold its permission, at `/ext/<id>/<path>`.
2. On first visit it imports `/api/ext/<id><ui.module>`. The host forwards the request with a request token like any route, so the extension serves the module only to signed-in callers.
3. It creates the page's `element`, sets its `studio` property, and attaches it to the page frame.

The module is one self-contained file served as `text/javascript`. It only defines elements and does not touch the document outside them.

## The `studio` property

```ts
interface StudioContext {
  extensionId: string;
  user: { id: string; persona: 'student' | 'faculty' | 'researcher' | 'admin'; permissions: string[] };
  fetch(path: string, init?: RequestInit): Promise<Response>;
}
```

`fetch` calls the extension's own routes: `studio.fetch('/summary')` requests `/api/ext/<id>/summary` with the caller's session and the header the host requires on writes. It is the only way the element reaches the server. `user.permissions` is for showing and hiding controls; the server checks again on every call.

The shell sets `studio` before the element is connected, so an element reads it in `connectedCallback`.

## Isolation

The admin chooses at approval how the shell runs the module:

| Mode | How | For |
|---|---|---|
| Trusted | The element is created in the shell's document. | Extensions the university reviewed |
| Sandboxed | The element is created inside an `<iframe sandbox="allow-scripts">` with no access to the shell's origin. `studio.fetch` crosses to the shell by `postMessage`, and the shell forwards only calls to the extension's own routes. | Everything else |

The module is the same in both modes, so an extension does not need to know which one it runs in.

## Look

The shell defines the design tokens of [docs/DESIGN.md](../../docs/DESIGN.md) as CSS custom properties, which reach into shadow roots: `--color-text`, `--color-muted`, `--color-line`, `--color-action`, `--color-ok`, `--color-warn`, `--color-err`, `--font-sans`, `--font-mono`, `--radius-box` and the rest. An element uses them and no colours or fonts of its own, shows loading, empty and error states, and is usable by keyboard alone.
