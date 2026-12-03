(() => {
  if (window.parent === window) return;
  const page = new URL(document.baseURI);
  const root = page.pathname.split("/").slice(0, 4).join("/") + "/";
  const inside = (url) => url.origin === page.origin && url.pathname.startsWith(root);
  const send = (method, path, body) => {
    window.parent.postMessage(
      { kind: "studio-ext-request", method, path, body, contentType: "application/x-www-form-urlencoded" },
      "*",
    );
  };
  document.onsubmit = (event) => {
    const form = event.target;
    const submitter = event.submitter;
    const own = (name) => submitter && submitter.hasAttribute("form" + name);
    const method = (own("method") ? submitter.formMethod : form.method).toUpperCase();
    if (method !== "GET" && method !== "POST") return;
    event.preventDefault();
    const url = new URL(own("action") ? submitter.formAction : form.action);
    if (!inside(url)) {
      send(method, url.href, "");
      return;
    }
    const fields = new URLSearchParams(new FormData(form, submitter)).toString();
    if (method === "POST") {
      send(method, url.pathname + url.search, fields);
    } else {
      url.search = fields;
      send(method, url.pathname + url.search, "");
    }
  };
  document.onclick = (event) => {
    const link = event.target instanceof Element ? event.target.closest("a[href]") : null;
    if (!link || link.getAttribute("href").startsWith("#")) return;
    const url = new URL(link.href);
    if (!inside(url)) {
      link.target = "_blank";
      link.rel = "noopener noreferrer";
      return;
    }
    if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    send("GET", url.pathname + url.search, "");
  };
  window.onmessage = (event) => {
    if (event.source !== window.parent || !event.data || event.data.kind !== "studio-ext-response") return;
    document.open();
    document.write(event.data.html);
    document.close();
  };
})();
