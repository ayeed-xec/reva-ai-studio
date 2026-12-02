const styles = `
  :host { display: block; font-family: var(--font-sans); color: var(--color-text); }
  h1 { margin: 0 0 4px; font-size: 20px; line-height: 28px; font-weight: 600; color: var(--color-ink); }
  p { margin: 0 0 16px; font-size: 13px; line-height: 20px; color: var(--color-muted); }
  .panel { border: 1px solid var(--color-line); border-radius: var(--radius-box); padding: 16px; }
  .error { color: var(--color-err); background: var(--color-err-bg); }
  table { width: 100%; border-collapse: collapse; font-size: 14px; line-height: 22px; }
  th { text-align: left; font-weight: 500; color: var(--color-muted); border-bottom: 1px solid var(--color-line); padding: 8px; }
  td { border-bottom: 1px solid var(--color-line); padding: 8px; vertical-align: top; }
  td.number { font-family: var(--font-mono); font-variant-numeric: tabular-nums; }
  button { font: inherit; color: var(--color-action); background: none; border: 1px solid var(--color-line-strong, var(--color-line)); border-radius: var(--radius-box); padding: 4px 12px; cursor: pointer; }
  button:focus-visible { outline: 2px solid var(--color-action); outline-offset: 2px; }
`;

const columns = ['Lab', 'Version', 'Responses', 'Average rating', 'Latest comment'];

function cell(text, numeric) {
  const td = document.createElement('td');
  td.textContent = text;
  if (numeric) {
    td.className = 'number';
  }
  return td;
}

class LabFeedbackSummary extends HTMLElement {
  connectedCallback() {
    this.root = this.root ?? this.attachShadow({ mode: 'open' });
    void this.load();
  }

  frame(...content) {
    const style = document.createElement('style');
    style.textContent = styles;
    const heading = document.createElement('h1');
    heading.textContent = 'Lab feedback';
    const lead = document.createElement('p');
    lead.textContent = 'How students rated each published lab, out of 5.';
    this.root.replaceChildren(style, heading, lead, ...content);
  }

  message(text, kind) {
    const panel = document.createElement('div');
    panel.className = kind === 'error' ? 'panel error' : 'panel';
    panel.setAttribute('role', kind === 'error' ? 'alert' : 'status');
    panel.textContent = text;
    return panel;
  }

  async load() {
    this.frame(this.message('Loading ratings.', 'status'));
    try {
      const response = await this.studio.fetch('/summary');
      if (response.status === 403) {
        this.frame(this.message('You need the lab-feedback.view permission to see ratings. Ask an admin to grant it.', 'error'));
        return;
      }
      if (!response.ok) {
        throw new Error(`the extension answered ${response.status}`);
      }
      const { labs } = await response.json();
      this.frame(labs.length === 0 ? this.message('No lab has been published yet, so there are no ratings.', 'status') : this.table(labs));
    } catch (error) {
      const retry = document.createElement('button');
      retry.type = 'button';
      retry.textContent = 'Try again';
      retry.addEventListener('click', () => void this.load());
      this.frame(this.message(`Ratings could not be loaded: ${error.message}.`, 'error'), retry);
    }
  }

  table(labs) {
    const table = document.createElement('table');
    const head = table.createTHead().insertRow();
    for (const column of columns) {
      const th = document.createElement('th');
      th.scope = 'col';
      th.textContent = column;
      head.append(th);
    }
    const body = table.createTBody();
    for (const lab of labs) {
      const row = body.insertRow();
      row.append(
        cell(lab.title),
        cell(String(lab.version), true),
        cell(String(lab.responses), true),
        cell(lab.average_rating === null ? 'No ratings yet' : lab.average_rating.toFixed(1), lab.average_rating !== null),
        cell(lab.latest_comment ?? 'None'),
      );
    }
    return table;
  }
}

customElements.define('lab-feedback-summary', LabFeedbackSummary);
