(() => {
  if (window.parent === window) return;
  const home = new URL(document.baseURI).origin;
  const send = (method, url, body) => {
    window.parent.postMessage(
      {
        kind: "studio-ext-request",
        method,
        path: url.pathname + url.search,
        body,
        contentType: "application/x-www-form-urlencoded",
      },
      "*",
    );
  };
  document.onsubmit = (event) => {
    const form = event.target;
    const submitter = event.submitter;
    const own = (name) => submitter && submitter.hasAttribute("form" + name);
    const method = (own("method") ? submitter.formMethod : form.method).toUpperCase();
    const url = new URL(own("action") ? submitter.formAction : form.action);
    if ((method !== "GET" && method !== "POST") || url.origin !== home) return;
    event.preventDefault();
    const fields = new URLSearchParams(new FormData(form, submitter)).toString();
    if (method === "POST") {
      send(method, url, fields);
    } else {
      url.search = fields;
      send(method, url, "");
    }
  };
  document.onclick = (event) => {
    const link = event.target instanceof Element ? event.target.closest("a[href]") : null;
    if (!link || link.target || link.getAttribute("href").startsWith("#")) return;
    if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    const url = new URL(link.href);
    if (url.origin !== home) return;
    event.preventDefault();
    send("GET", url, "");
  };
  window.onmessage = (event) => {
    if (event.source !== window.parent || !event.data || event.data.kind !== "studio-ext-response") return;
    document.open();
    document.write(event.data.html);
    document.close();
  };
})();
