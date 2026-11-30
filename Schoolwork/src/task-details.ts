import { priority, type Assignment, type Organizer, type TaskDetails } from './bridge';
import { fillListOptions, fillSectionOptions } from './organizer';
import { element, node } from './ui';

function lines(value: string): string[] {
  return value.split(/\r?\n/).map(part => part.trim()).filter(Boolean);
}

function isWebLink(value: string): boolean {
  if (!/^https?:\/\/[^/\\]/i.test(value) || /[\s\\]/.test(value)) return false;
  try {
    return Boolean(new URL(value).hostname);
  } catch {
    return false;
  }
}

export function setupTaskEditor() {
  const placement = element('task-placement', HTMLDivElement);
  const list = element('task-list', HTMLSelectElement);
  const sectionField = element('task-section-field', HTMLDivElement);
  const section = element('task-section', HTMLSelectElement);
  const metadata = element('task-metadata', HTMLDetailsElement);
  const notes = element('task-notes', HTMLTextAreaElement);
  const tags = element('task-tags', HTMLTextAreaElement);
  const flag = element('task-flag', HTMLInputElement);
  const rank = element('task-priority', HTMLSelectElement);
  const links = element('task-links', HTMLTextAreaElement);
  const subtasks = element('task-subtasks', HTMLUListElement);
  let organizer: Organizer | null = null;
  let linked = false;

  function showSections(value = ''): void {
    const selected = organizer?.lists.find(item => item.id === list.value);
    fillSectionOptions(section, selected, 'No section', value);
    sectionField.hidden = !selected?.sections.length;
  }

  function addSubtask(title = '', completed = false): HTMLInputElement {
    const row = node('li', '', '');
    const name = node('input', 'subtask-title', '');
    const check = node('input', 'subtask-completed', '');
    const remove = node('button', 'button', 'Remove');
    check.type = 'checkbox';
    check.checked = completed;
    check.setAttribute('aria-label', 'Mark subtask complete');
    name.setAttribute('aria-label', 'Subtask title');
    name.required = true;
    name.maxLength = 160;
    name.value = title;
    remove.type = 'button';
    remove.addEventListener('click', () => row.remove());
    row.append(check, name, remove);
    subtasks.append(row);
    return name;
  }

  function open(data: Organizer, item: Assignment | undefined, selectedList: string): void {
    organizer = data;
    linked = Boolean(item?.apple);
    placement.hidden = linked;
    metadata.hidden = linked;
    metadata.open = false;
    const extra = item?.extra;
    list.replaceChildren(new Option('No list', ''));
    fillListOptions(list, data, false);
    const preferred = extra?.listId ?? (item ? '' : selectedList);
    if (Array.from(list.options).some(option => option.value === preferred)) list.value = preferred;
    placement.hidden = linked || list.options.length < 2;
    showSections(extra?.sectionId ?? '');
    notes.value = extra?.notes ?? '';
    tags.value = extra?.tags.join('\n') ?? '';
    rank.value = extra?.priority ?? 'none';
    flag.checked = extra?.flagged ?? false;
    links.value = extra?.links.join('\n') ?? '';
    links.setCustomValidity('');
    subtasks.replaceChildren();
    if (!linked) for (const subtask of extra?.subtasks ?? []) addSubtask(subtask.title, subtask.completed);
  }

  function read(): TaskDetails | undefined {
    if (linked) return undefined;
    const urls = lines(links.value);
    if (urls.some(url => !isWebLink(url))) {
      metadata.open = true;
      links.setCustomValidity('Enter one valid HTTP or HTTPS URL per line.');
      links.reportValidity();
      throw new Error('Enter one valid HTTP or HTTPS URL per line.');
    }
    return {
      listId: list.value || null,
      sectionId: section.value || null,
      notes: notes.value,
      tags: lines(tags.value),
      flagged: flag.checked,
      priority: priority(rank.value),
      links: urls,
      subtasks: Array.from(subtasks.querySelectorAll('li'), row => ({
        title: row.querySelector<HTMLInputElement>('.subtask-title')!.value.trim(),
        completed: row.querySelector<HTMLInputElement>('.subtask-completed')!.checked,
      })),
    };
  }

  list.addEventListener('change', () => showSections());
  links.addEventListener('input', () => links.setCustomValidity(''));
  element('add-subtask', HTMLButtonElement).addEventListener('click', () => addSubtask().focus());
  return { open, read };
}

export function visibleDetails(item: Assignment) {
  const { extra, apple } = item;
  return apple ? {
    notes: apple.notes,
    tags: apple.tags,
    flagged: apple.flagged,
    priority: apple.priority,
    links: [],
    subtasks: apple.subtasks.map(title => ({ title, completed: false })),
  } : extra;
}

export function reminderDetails(item: Assignment): HTMLDetailsElement | null {
  const { flagged, priority, notes, tags, links, subtasks } = visibleDetails(item);
  const attributes = [flagged ? 'Flagged' : '', priority === 'none' ? '' : `${priority} priority`].filter(Boolean);
  if (!notes && !attributes.length && !tags.length && !links.length && !subtasks.length) return null;
  const details = node('details', 'apple-details', '');
  details.append(node('summary', '', 'Reminder details'));
  if (notes) details.append(node('p', 'apple-notes', notes));
  if (attributes.length) details.append(node('p', 'apple-attributes', attributes.join(' · ')));
  if (tags.length) details.append(node('p', '', tags.map(tag => `#${tag}`).join(' ')));
  if (links.length) {
    const list = node('ul', 'task-links', '');
    for (const link of links) {
      const row = node('li', '', '');
      const text = node('input', '', '');
      text.value = link;
      text.readOnly = true;
      text.setAttribute('aria-label', 'Link address');
      text.addEventListener('focus', () => text.select());
      row.append(text);
      list.append(row);
    }
    details.append(list);
  }
  if (subtasks.length) {
    const list = node('ul', '', '');
    for (const subtask of subtasks) {
      const row = node('li', subtask.completed ? 'subtask-done' : '', subtask.title);
      if (subtask.completed) row.append(node('span', 'visually-hidden', ' (completed)'));
      list.append(row);
    }
    details.append(list);
  }
  return details;
}
