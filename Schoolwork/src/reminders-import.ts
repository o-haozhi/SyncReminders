import { api, type ImportChoice, type ImportRow, type ImportStatus } from './bridge';
import { deadline, element, errorText, message, node } from './ui';

const labels: Record<ImportStatus, string> = {
  add: 'Add', update: 'Update', unchanged: 'Already up to date', review: 'Choose a match', skip: 'Skipped',
};

export function setupReminderImport(
  mutate: (output: HTMLElement, apply: () => ReturnType<typeof api.snapshot>) => Promise<boolean>,
): void {
  const open = element('open-import', HTMLButtonElement);
  const dialog = element('reminders-import', HTMLDialogElement);
  const form = element('reminders-import-form', HTMLFormElement);
  const listName = element('import-list', HTMLInputElement);
  const file = element('import-file', HTMLInputElement);
  const content = element('import-content', HTMLTextAreaElement);
  const source = element('import-source', HTMLDivElement);
  const result = element('import-result', HTMLElement);
  const summary = element('import-summary', HTMLParagraphElement);
  const rows = element('import-rows', HTMLOListElement);
  const error = element('import-error', HTMLParagraphElement);
  const success = element('import-success', HTMLParagraphElement);
  const cancel = element('cancel-import', HTMLButtonElement);
  const close = element('close-import', HTMLButtonElement);
  const previewButton = element('preview-import', HTMLButtonElement);
  const editExport = element('edit-import', HTMLButtonElement);
  const apply = element('apply-import', HTMLButtonElement);
  const selections = new Map<number, HTMLSelectElement>();

  let busy = false;
  let preview: Awaited<ReturnType<typeof api.previewImport>> | null = null;

  function updateActions(): void {
    const rows = preview?.rows ?? [];
    source.hidden = preview !== null;
    previewButton.hidden = preview !== null;
    editExport.hidden = preview === null;
    apply.hidden = rows.length === 0;
    const needsReview = [...selections.values()].some(select => !select.value);
    const changes = rows.some(row => row.status === 'add' || row.status === 'update')
      || [...selections.values()].some(select => select.value && select.value !== 'skip');
    apply.disabled = busy || needsReview || !changes;
  }

  function setBusy(value: boolean): void {
    busy = value;
    for (const field of [listName, file, content, cancel, close, previewButton, editExport, ...selections.values()]) {
      field.disabled = value;
    }
    updateActions();
  }

  function clearPreview(): void {
    preview = null;
    selections.clear();
    rows.replaceChildren();
    result.hidden = true;
    message(error, null);
    updateActions();
  }

  function previewRow(row: ImportRow): HTMLLIElement {
    const entry = node('li', 'import-row', '');
    entry.append(node('h3', '', row.title));
    const detail = row.details ? deadline(row.details.dueDate, row.details.dueTime).textContent : null;
    const parts = [labels[row.status], ...(row.submitted === true ? ['Submitted'] : []), detail];
    entry.append(node('p', '', parts.filter(Boolean).join(' · ')));
    if (row.previous) {
      const { title, dueDate, dueTime } = row.previous.details;
      const old = deadline(dueDate, dueTime).textContent;
      entry.append(node('p', '', `Currently in Schoolwork · ${title} · ${old}${row.previous.submitted ? ' · Submitted' : ''}`));
    }
    if (row.issue) entry.append(node('p', '', row.issue));

    if (row.status === 'review') {
      const select = node('select', '', '');
      select.setAttribute('aria-label', `Import action for reminder ${row.row}, ${row.title}`);
      select.append(new Option('Choose an action', ''), new Option('Skip this reminder', 'skip'),
        new Option('Add as a separate assignment', 'add'));
      for (const match of row.matches) {
        const { title, dueDate, dueTime } = match.details;
        const due = deadline(dueDate, dueTime).textContent;
        select.append(new Option(`Update ${title} · ${due}${match.submitted ? ' · Submitted' : ''}`, match.id));
      }
      select.addEventListener('change', updateActions);
      selections.set(row.row, select);
      entry.append(select);
    }
    return entry;
  }

  open.addEventListener('click', () => {
    clearPreview();
    message(success, null);
    content.value = '';
    file.value = '';
    dialog.showModal();
    listName.focus();
  });
  for (const button of [cancel, close]) {
    button.addEventListener('click', () => { if (!busy) dialog.close(); });
  }
  dialog.addEventListener('cancel', event => { if (busy) event.preventDefault(); });
  editExport.addEventListener('click', () => {
    clearPreview();
    content.focus();
  });
  listName.addEventListener('input', clearPreview);
  content.addEventListener('input', clearPreview);
  file.addEventListener('change', async () => {
    const selected = file.files?.[0];
    if (!selected) return;
    clearPreview();
    content.value = '';
    setBusy(true);
    try {
      if (selected.size > 1024 * 1024) throw new Error('Choose a Shortcut text export of 1 MB or less.');
      content.value = await selected.text();
    } catch (cause) {
      message(error, errorText(cause));
    } finally {
      setBusy(false);
    }
  });

  form.addEventListener('submit', async event => {
    event.preventDefault();
    if (busy) return;
    clearPreview();
    setBusy(true);
    try {
      preview = await api.previewImport(listName.value, content.value);
      const counts = { add: 0, update: 0, unchanged: 0, review: 0, skip: 0 };
      for (const row of preview.rows) counts[row.status]++;
      const changes = [
        [counts.add, 'to add'], [counts.update, 'to update'], [counts.unchanged, 'unchanged'],
        [counts.review, 'to review'], [counts.skip, 'skipped'],
      ].filter(([count]) => count).map(parts => parts.join(' ')).join(' · ');
      summary.textContent = `${listName.value.trim()} · ${changes}`;
      rows.replaceChildren(...preview.rows.map(previewRow));
      result.hidden = false;
    } catch (cause) {
      message(error, errorText(cause));
    } finally {
      setBusy(false);
      if (preview) editExport.focus();
    }
  });

  apply.addEventListener('click', async () => {
    if (!preview || apply.disabled) return;
    const choices: ImportChoice[] = [];
    for (const [row, select] of selections) {
      const value = select.value;
      if (!value) return;
      choices.push({ row, action: value === 'add' || value === 'skip' ? { kind: value } : { kind: 'update', id: value } });
    }
    const revision = preview.revision;
    setBusy(true);
    try {
      if (await mutate(error, () => api.importReminders(listName.value, content.value, revision, choices))) {
        dialog.close();
        message(success, 'Apple Reminders import complete.');
      }
    } finally {
      setBusy(false);
    }
  });
}
