const STYLES = `
:host { display: block; font-family: var(--font-sans); color: var(--color-text); }
h1 { margin: 0 0 4px; font-size: 20px; line-height: 28px; font-weight: 600; color: var(--color-ink); }
p { margin: 0 0 16px; font-size: 14px; line-height: 22px; color: var(--color-muted); }
p.error { color: var(--color-err); }
table { width: 100%; border-collapse: collapse; border: 1px solid var(--color-line); border-radius: var(--radius-box); }
th, td { padding: 8px 16px; text-align: left; font-size: 14px; line-height: 22px; border-bottom: 1px solid var(--color-line); }
th { font-weight: 500; color: var(--color-muted); }
td.date { font-family: var(--font-mono); font-variant-numeric: tabular-nums; }
`;

function paragraph(text, className) {
  const element = document.createElement('p');
  element.textContent = text;
  if (className) {
    element.className = className;
  }
  return element;
}

function badgeTable(badges) {
  const table = document.createElement('table');
  const head = table.createTHead().insertRow();
  for (const title of ['Lab', 'Awarded on']) {
    const cell = document.createElement('th');
    cell.scope = 'col';
    cell.textContent = title;
    head.append(cell);
  }
  const body = table.createTBody();
  for (const badge of badges) {
    const row = body.insertRow();
    row.insertCell().textContent = badge.lab_title;
    const date = row.insertCell();
    date.className = 'date';
    date.textContent = new Date(badge.awarded_at).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: 'numeric' });
  }
  return table;
}

class LabBadgesPage extends HTMLElement {
  connectedCallback() {
    const root = this.shadowRoot ?? this.attachShadow({ mode: 'open' });
    const style = document.createElement('style');
    style.textContent = STYLES;
    const heading = document.createElement('h1');
    heading.textContent = 'Lab badges';
    const region = document.createElement('div');
    region.setAttribute('role', 'status');
    region.setAttribute('aria-live', 'polite');
    region.append(paragraph('Loading your badges.'));
    root.replaceChildren(style, heading, region);
    void this.load(region);
  }

  async load(region) {
    try {
      const response = await this.studio.fetch('/badges');
      if (!response.ok) {
        throw new Error(String(response.status));
      }
      const { badges } = await response.json();
      region.replaceChildren(
        badges.length === 0 ? paragraph('No badges yet. Score full marks on a lab to earn one.') : badgeTable(badges),
      );
    } catch {
      region.replaceChildren(paragraph('Your badges could not be loaded. Reload the page to try again.', 'error'));
    }
  }
}

customElements.define('lab-badges-page', LabBadgesPage);
