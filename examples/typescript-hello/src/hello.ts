import { Extension, type Request } from "@reva-studio/extension-sdk";

const extension = Extension.fromEnvironment(new URL("../../plugin.json", import.meta.url));

const escapeHtml = (text: string) =>
  text.replace(/[&<>"']/g, (character) => `&#${character.charCodeAt(0)};`);

async function labsPublished(): Promise<number> {
  const entry = await extension.host.getValue("labs_published");
  return typeof entry?.value === "number" ? entry.value : 0;
}

async function greetingFor(request: Request): Promise<string> {
  const person = await extension.host.getUser(request.context.userId);
  return `Hello, ${person.display_name}`;
}

extension
  .route("GET", "/greeting", async (request) => ({
    message: await greetingFor(request),
    labs_published: await labsPublished(),
  }))
  .page(
    "/hello",
    async (request) =>
      `<!doctype html><html lang="en"><title>Hello</title><h1>${escapeHtml(await greetingFor(request))}</h1>` +
      `<p>Labs published since this extension was installed: ${await labsPublished()}</p></html>`,
  )
  .event("labs.published", async () => {
    await extension.host.putValue("labs_published", (await labsPublished()) + 1);
  });

await extension.listen();
console.log(`${extension.manifest.name} is listening on ${extension.manifest.base_url}`);
