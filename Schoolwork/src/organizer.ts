import { api, type Organizer, type OrganizerAction, type OrganizerList } from './bridge';
import { element, message, node } from './ui';

type Mutate = (output: HTMLElement, apply: typeof api.snapshot) => Promise<boolean>;

export function listBuckets(items: OrganizerList[], groups: Organizer['groups']): { name: string; lists: OrganizerList[] }[] {
  return [
    { name: 'Pinned', lists: items.filter(item => item.pinned) },
    ...groups.map(group => ({ name: group.name, lists: items.filter(item => !item.pinned && item.groupId === group.id) })),
    { name: 'Ungrouped', lists: items.filter(item => !item.pinned && item.groupId === null) },
  ];
}

export function fillListOptions(select: HTMLSelectElement, data: Organizer, includeApple: boolean): void {
  const items = data.lists.filter(item => includeApple || !item.apple);
  for (const bucket of listBuckets(items, data.groups)) {
    if (!bucket.lists.length) continue;
    const group = node('optgroup', '', '');
    group.label = bucket.name;
    group.append(...bucket.lists.map(item => new Option(item.name, item.id)));
    select.append(group);
  }
}

export function fillSectionOptions(
  select: HTMLSelectElement, item: OrganizerList | undefined, first: string, value: string,
): void {
  select.replaceChildren(new Option(first, ''), ...(item?.sections ?? []).map(section => new Option(section.name, section.id)));
  if (Array.from(select.options).some(option => option.value === value)) select.value = value;
}

function fillGroupOptions(select: HTMLSelectElement, data: Organizer, value: string | null): void {
  select.replaceChildren(new Option('No group', ''), ...data.groups.map(group => new Option(group.name, group.id)));
  if (value) select.value = value;
}

export function setupOrganizer(mutate: Mutate): (data: Organizer) => void {
  const open = element('open-organizer', HTMLButtonElement);
  const dialog = element('organizer', HTMLDialogElement);
  const output = element('organizer-error', HTMLParagraphElement);
  const list = element('organizer-lists', HTMLDivElement);
  const createList = element('create-list', HTMLFormElement);
  const newListName = element('new-list-name', HTMLInputElement);
  const newListGroup = element('new-list-group', HTMLSelectElement);
  const createGroup = element('create-group', HTMLFormElement);
  const newGroupName = element('new-group-name', HTMLInputElement);
  let organizer: Organizer | null = null;
  let revision = '';
  let busy = false;

  async function apply(action: OrganizerAction): Promise<boolean> {
    if (busy) return false;
    busy = true;
    try {
      return await mutate(output, () => api.organize(action));
    } finally {
      busy = false;
    }
  }

  function actionButton(label: string, description: string, action: OrganizerAction, disabled = false): HTMLButtonElement {
    const button = node('button', 'button', label);
    button.type = 'button';
    button.setAttribute('aria-label', description);
    button.disabled = disabled;
    button.addEventListener('click', () => void apply(action));
    return button;
  }

  function nameForm(
    label: string, oldName: string, buttonLabel: string, action: (name: string) => OrganizerAction,
  ): HTMLFormElement {
    const form = node('form', 'organizer-name', '');
    const input = node('input', '', '');
    const button = node('button', 'button', buttonLabel);
    input.required = true;
    input.maxLength = 100;
    input.value = oldName;
    input.setAttribute('aria-label', label);
    button.type = 'submit';
    form.append(input, button);
    form.addEventListener('submit', async event => {
      event.preventDefault();
      const name = input.value.trim();
      if (name && await apply(action(name)) && !oldName) input.value = '';
    });
    return form;
  }

  function card(item: OrganizerList, up: boolean, down: boolean, data: Organizer): HTMLElement {
    const result = node('section', 'organizer-card', '');
    const heading = node('h4', '', item.name);
    result.append(heading);
    if (item.apple) result.append(node('p', 'apple-source', 'Paired iPhone list'));
    const group = node('select', '', '');
    group.setAttribute('aria-label', `Group for ${item.name}`);
    fillGroupOptions(group, data, item.groupId);
    group.addEventListener('change', async () => {
      if (!await apply({ kind: 'setListGroup', id: item.id, groupId: group.value || null })) {
        group.value = item.groupId ?? '';
      }
    });
    const actions = node('div', 'organizer-actions', '');
    actions.append(
      actionButton(item.pinned ? 'Unpin' : 'Pin', `${item.pinned ? 'Unpin' : 'Pin'} ${item.name}`,
        { kind: 'setPinned', id: item.id, pinned: !item.pinned }),
      actionButton('Move up', `Move ${item.name} up`, { kind: 'moveList', id: item.id, up: true }, !up),
      actionButton('Move down', `Move ${item.name} down`, { kind: 'moveList', id: item.id, up: false }, !down),
    );
    result.append(group, actions);
    if (!item.apple) {
      const details = node('details', 'organizer-edit', '');
      details.dataset.listId = item.id;
      details.append(node('summary', '', 'Name and sections'));
      details.append(nameForm(`List name for ${item.name}`, item.name, 'Rename',
        name => ({ kind: 'renameList', id: item.id, name })));
      for (const section of item.sections) {
        details.append(nameForm(`Section name for ${section.name} in ${item.name}`, section.name, 'Rename',
          name => ({ kind: 'renameSection', id: section.id, listId: item.id, name })));
      }
      details.append(nameForm(`New section in ${item.name}`, '', 'Add section',
        name => ({ kind: 'addSection', listId: item.id, name })));
      result.append(details);
    }
    return result;
  }

  function render(): void {
    const data = organizer;
    if (!data) return;
    const expanded = new Set(Array.from(list.querySelectorAll<HTMLDetailsElement>('details[open]'), item => item.dataset.listId));
    const scroll = dialog.scrollTop;
    const groups = data.groups.map(group => {
      const row = node('div', 'organizer-group', '');
      row.append(nameForm(`Group name for ${group.name}`, group.name, 'Rename group',
        name => ({ kind: 'renameGroup', id: group.id, name })));
      return row;
    });
    const buckets = listBuckets(data.lists, data.groups).filter(bucket => bucket.lists.length);
    list.replaceChildren(...groups, ...buckets.map(bucket => {
      const section = node('section', 'organizer-bucket', '');
      section.append(node('h3', '', bucket.name));
      section.append(...bucket.lists.map((item, index) => card(item, index > 0, index < bucket.lists.length - 1, data)));
      return section;
    }));
    for (const details of list.querySelectorAll<HTMLDetailsElement>('details')) {
      details.open = expanded.has(details.dataset.listId);
    }
    fillGroupOptions(newListGroup, data, newListGroup.value || null);
    dialog.scrollTop = scroll;
  }

  open.addEventListener('click', () => {
    message(output, null);
    render();
    dialog.showModal();
  });
  element('close-organizer', HTMLButtonElement).addEventListener('click', () => { if (!busy) dialog.close(); });
  dialog.addEventListener('cancel', event => { if (busy) event.preventDefault(); });
  createList.addEventListener('submit', async event => {
    event.preventDefault();
    const name = newListName.value.trim();
    if (name && await apply({ kind: 'addList', name, groupId: newListGroup.value || null })) newListName.value = '';
  });
  createGroup.addEventListener('submit', async event => {
    event.preventDefault();
    const name = newGroupName.value.trim();
    if (name && await apply({ kind: 'addGroup', name })) newGroupName.value = '';
  });
  return data => {
    const next = JSON.stringify(data);
    organizer = data;
    open.disabled = false;
    if (dialog.open && next !== revision) render();
    revision = next;
  };
}
