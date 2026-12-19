import { priority, type Assignment, type EditScope, type EarlyAlert, type EarlyUnit, type Organizer, type RecurrenceFrequency, type RecurrenceRule, type TaskDetails } from './bridge';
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

  // Early alert controls
  const earlyAlertToggle = element('early-alert-toggle', HTMLSelectElement);
  const earlyCustomFields = element('early-custom-fields', HTMLDivElement);
  const earlyAmount = element('early-amount', HTMLInputElement);
  const earlyUnit = element('early-unit', HTMLSelectElement);

  // Repeat controls
  const repeatSection = element('repeat-section', HTMLDivElement);
  const taskRepeat = element('task-repeat', HTMLSelectElement);
  const repeatIntervalField = element('repeat-interval-field', HTMLDivElement);
  const repeatInterval = element('repeat-interval', HTMLInputElement);
  const repeatUnitLabel = element('repeat-unit-label', HTMLSpanElement);
  const repeatEndField = element('repeat-end-field', HTMLDivElement);
  const repeatEndDate = element('repeat-end-date', HTMLInputElement);
  const editScopeField = element('edit-scope-field', HTMLDivElement);
  const editScope = element('edit-scope', HTMLSelectElement);

  let organizer: Organizer | null = null;
  let linked = false;
  let currentItem: Assignment | undefined;

  function updateEarlyAlertDisplay(): void {
    earlyCustomFields.hidden = earlyAlertToggle.value !== 'custom';
  }

  function updateRepeatDisplay(): void {
    const isRepeating = taskRepeat.value !== 'none';
    repeatIntervalField.hidden = !isRepeating;
    repeatEndField.hidden = !isRepeating;

    const unitLabels: Record<string, string> = {
      daily: 'days',
      weekly: 'weeks',
      monthly: 'months',
      yearly: 'years',
    };
    repeatUnitLabel.textContent = unitLabels[taskRepeat.value] ?? 'days';
    editScopeField.hidden = !isRepeating || !currentItem?.extra.recurrence || currentItem.status === 'submitted';
  }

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

  function updateDestination(): void {
    const paired = Boolean(currentItem?.creation || organizer?.lists.some(l => l.apple && l.id === list.value));
    metadata.hidden = repeatSection.hidden = linked || paired;
    for (const group of [metadata, repeatSection]) {
      for (const field of group.querySelectorAll<HTMLInputElement>('input, textarea, select')) {
        field.disabled = group.hidden;
      }
    }
    if (paired) sectionField.hidden = true;
    element('creation-note', HTMLParagraphElement).hidden = linked || !paired;
  }

  function open(data: Organizer, item: Assignment | undefined, selectedList: string, eligible: string[]): void {
    organizer = data;
    currentItem = item;
    linked = Boolean(item?.apple);
    placement.hidden = linked;
    metadata.hidden = linked;
    metadata.open = false;
    repeatSection.hidden = linked;

    const extra = item?.extra;
    list.replaceChildren(new Option('No list', ''));
    fillListOptions(list, data, false);
    list.disabled = Boolean(item?.creation);
    for (const target of data.lists) {
      if (target.apple && (item ? item.creation && target.id === extra?.listId : eligible.includes(target.id))) {
        list.add(new Option(target.name + ' (iPhone)', target.id));
      }
    }
    const preferred = extra?.listId ?? (item ? '' : selectedList);
    if (Array.from(list.options).some(option => option.value === preferred)) list.value = preferred;
    placement.hidden = linked || list.options.length < 2;
    showSections(extra?.sectionId ?? '');
    updateDestination();
    notes.value = extra?.notes ?? '';
    tags.value = extra?.tags.join('\n') ?? '';
    rank.value = extra?.priority ?? 'none';
    flag.checked = extra?.flagged ?? false;
    links.value = extra?.links.join('\n') ?? '';
    links.setCustomValidity('');
    subtasks.replaceChildren();
    if (!linked) for (const subtask of extra?.subtasks ?? []) addSubtask(subtask.title, subtask.completed);

    // Initialize early alert
    if (extra?.earlyAlert) {
      const { amount, unit } = extra.earlyAlert;
      const common = `${amount}-${unit}`;
      if (Array.from(earlyAlertToggle.options).some(opt => opt.value === common)) {
        earlyAlertToggle.value = common;
      } else {
        earlyAlertToggle.value = 'custom';
        earlyAmount.value = String(amount);
        earlyUnit.value = unit;
      }
    } else {
      earlyAlertToggle.value = 'none';
    }
    updateEarlyAlertDisplay();

    // Initialize recurrence
    if (!linked && extra?.recurrence) {
      taskRepeat.value = extra.recurrence.frequency;
      repeatInterval.value = String(extra.recurrence.interval || 1);
      repeatEndDate.value = extra.recurrence.endDate ?? '';
      editScope.value = 'thisOccurrence';
    } else {
      taskRepeat.value = 'none';
      repeatInterval.value = '1';
      repeatEndDate.value = '';
      editScope.value = 'thisOccurrence';
    }
    updateRepeatDisplay();
  }

  function readEarlyAlert(): EarlyAlert | null {
    if (earlyAlertToggle.value === 'none') return null;
    if (earlyAlertToggle.value === 'custom') {
      const amt = Number.parseInt(earlyAmount.value, 10);
      if (Number.isNaN(amt) || amt <= 0 || amt > 1000) {
        throw new Error('Enter a valid early alert interval between 1 and 1000.');
      }
      return { amount: amt, unit: earlyUnit.value as EarlyUnit };
    }
    const parts = earlyAlertToggle.value.split('-');
    const amtStr = parts[0] ?? '15';
    const unitStr = parts[1] ?? 'minutes';
    return { amount: Number.parseInt(amtStr, 10), unit: unitStr as EarlyUnit };
  }

  function readRecurrence(): RecurrenceRule | null {
    if (linked || taskRepeat.value === 'none') return null;
    const interval = Number.parseInt(repeatInterval.value, 10);
    if (Number.isNaN(interval) || interval <= 0 || interval > 999) {
      throw new Error('Enter a repeat interval between 1 and 999.');
    }
    return {
      frequency: taskRepeat.value as RecurrenceFrequency,
      interval,
      endDate: repeatEndDate.value || null,
    };
  }

  function read(): TaskDetails | undefined {
    const early = readEarlyAlert();
    if (linked) {
      // Early alert is the only allowed PC setting for synced Apple items
      const existing = currentItem?.extra;
      return existing ? { ...existing, earlyAlert: early } : undefined;
    }
    if (currentItem?.creation || organizer?.lists.some(l => l.apple && l.id === list.value)) {
      return {
        listId: currentItem?.extra.listId ?? list.value, sectionId: null, earlyAlert: early,
        notes: '', tags: [], flagged: false, priority: 'none', links: [], subtasks: [], recurrence: null,
      };
    }
    const recurrence = readRecurrence();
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
      recurrence,
      seriesId: currentItem?.extra.seriesId ?? null,
      anchorDate: currentItem?.extra.anchorDate ?? null,
      earlyAlert: early,
    };
  }

  list.addEventListener('change', () => { showSections(); updateDestination(); });
  links.addEventListener('input', () => links.setCustomValidity(''));
  element('add-subtask', HTMLButtonElement).addEventListener('click', () => addSubtask().focus());
  earlyAlertToggle.addEventListener('change', updateEarlyAlertDisplay);
  taskRepeat.addEventListener('change', updateRepeatDisplay);
  function scope(): EditScope {
    return !editScopeField.hidden && editScope.value === 'thisOccurrence' ? 'thisOccurrence' : 'thisAndFuture';
  }
  return { open, read, scope };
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
    recurrence: null,
    earlyAlert: extra.earlyAlert,
  } : extra;
}

export function reminderDetails(item: Assignment): HTMLDetailsElement | null {
  const { flagged, priority, notes, tags, links, subtasks, recurrence, earlyAlert } = visibleDetails(item);
  const attributes = [
    flagged ? 'Flagged' : '',
    priority === 'none' ? '' : `${priority} priority`,
    recurrence ? `Repeats ${recurrence.frequency}${recurrence.interval > 1 ? ` (every ${recurrence.interval})` : ''}` : '',
    earlyAlert ? `Early alert: ${earlyAlert.amount} ${earlyAlert.unit} before` : '',
  ].filter(Boolean);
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
