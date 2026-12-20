import './styles.css';
import { listen } from '@tauri-apps/api/event';
import { api, priority, reminderChoice, type AppleDetails, type Assignment, type Draft, type FieldEdits, type TaskDetails } from './bridge';
import { element, errorText, message, node } from './ui';
import { setupReminderImport } from './reminders-import';
import { setupPhoneSync } from './phone-sync';
import { setupOrganizer } from './organizer';
import { setupTaskEditor, visibleDetails } from './task-details';

// Smart tile buttons & counts
const tileToday = element('tile-today', HTMLButtonElement);
const tileScheduled = element('tile-scheduled', HTMLButtonElement);
const tileAll = element('tile-all', HTMLButtonElement);
const tileFlagged = element('tile-flagged', HTMLButtonElement);
const tileCompleted = element('tile-completed', HTMLButtonElement);
const tileSubmit = element('tile-submit', HTMLButtonElement);

const countToday = element('count-today', HTMLSpanElement);
const countScheduled = element('count-scheduled', HTMLSpanElement);
const countAll = element('count-all', HTMLSpanElement);
const countFlagged = element('count-flagged', HTMLSpanElement);
const countCompleted = element('count-completed', HTMLSpanElement);
const countSubmit = element('count-submit', HTMLSpanElement);

// Pinned & Lists trees in sidebar
const pinnedSection = element('pinned-section', HTMLElement);
const pinnedTree = element('pinned-tree', HTMLDivElement);
const listsTree = element('lists-tree', HTMLDivElement);

// Sidebar tools
const openOrganizer = element('open-organizer', HTMLButtonElement);
const openImport = element('open-import', HTMLButtonElement);
const autostart = element('autostart', HTMLButtonElement);
const startupStatus = element('startup-status', HTMLParagraphElement);

// Main header elements
const heading = element('view-heading', HTMLHeadingElement);
const viewCount = element('view-count', HTMLSpanElement);
const summary = element('view-summary', HTMLParagraphElement);
const sourceBadgeWrap = element('source-badge-wrap', HTMLDivElement);
const add = element('add', HTMLButtonElement);

// Quick Add bar
const quickAddBox = element('quick-add-box', HTMLDivElement);
const quickAddForm = element('quick-add-form', HTMLFormElement);
const quickAddInput = element('quick-add-input', HTMLInputElement);
const quickAddList = element('quick-add-list', HTMLSelectElement);
const quickAddSection = element('quick-add-section', HTMLSelectElement);
const quickAddDate = element('quick-add-date', HTMLInputElement);
const quickAddCourse = element('quick-add-course', HTMLInputElement);
const quickAddBtn = element('quick-add-btn', HTMLButtonElement);
const quickAddNotice = element('quick-add-notice', HTMLDivElement);

// Filters
const filterDetails = element('filter-details', HTMLDetailsElement);
const search = element('assignment-search', HTMLInputElement);
const rank = element('assignment-priority', HTMLSelectElement);
const tag = element('assignment-tag', HTMLSelectElement);
const flag = element('assignment-flag', HTMLInputElement);

// Task scroll container & states
const assignmentScroll = element('assignment-scroll', HTMLDivElement);
const taskContainer = element('task-container', HTMLDivElement);
const empty = element('empty', HTMLElement);
const emptyHeading = element('empty-heading', HTMLHeadingElement);
const emptyDescription = element('empty-description', HTMLParagraphElement);
const pageError = element('error', HTMLParagraphElement);

// Dialogs: Editor
const editor = element('editor', HTMLDialogElement);
const editorHeading = element('editor-heading', HTMLHeadingElement);
const editorError = element('editor-error', HTMLParagraphElement);
const form = element('assignment-form', HTMLFormElement);
const title = element('title', HTMLInputElement);
const course = element('course', HTMLInputElement);
const dueDate = element('due-date', HTMLInputElement);
const dueTime = element('due-time', HTMLInputElement);
const reminders = element('reminders', HTMLSelectElement);
const reminderNote = element('reminder-note', HTMLParagraphElement);
const appleEditNote = element('apple-edit-note', HTMLParagraphElement);
const save = element('save', HTMLButtonElement);

// Dialogs: Delete
const deleteDialog = element('delete-dialog', HTMLDialogElement);
const deleteDescription = element('delete-description', HTMLParagraphElement);
const deleteError = element('delete-error', HTMLParagraphElement);
const deleteHeading = element('delete-heading', HTMLHeadingElement);
const confirmDelete = element('confirm-delete', HTMLButtonElement);
const cancelDelete = element('cancel-delete', HTMLButtonElement);

let data: Awaited<ReturnType<typeof api.snapshot>> | null = null;
let currentView = 'today';
let editing: Assignment | undefined;
let deleting: Assignment | null = null;
let changing = false;
let version = 0;
let loading = false;
let queuedRefresh = false;
let startsAtLogin: boolean | null = null;
let restoreFocusTarget: { index: number; hadFocus: boolean } | null = null;

const collapsedSections = new Set<string>();
const collapsedGroups = new Set<string>();

const taskEditor = setupTaskEditor();

// DD-048 predicate: unsubmitted tasks with non-blank course other than "personal"
function isSchoolwork(item: Assignment): boolean {
  if (item.status === 'submitted') return false;
  const c = item.details.course.trim();
  return c !== '' && c.toLowerCase() !== 'personal';
}

function updateCounts(snapshot: NonNullable<typeof data>): void {
  const outstanding = snapshot.assignments.filter(item => item.status !== 'submitted');
  const completed = snapshot.assignments.filter(item => item.status === 'submitted');
  const today = snapshot.today;

  const todayItems = outstanding.filter(item => item.details.dueDate === today || (item.details.dueDate !== null && item.details.dueDate < today));
  const scheduledItems = outstanding.filter(item => item.details.dueDate !== null);
  const flaggedItems = outstanding.filter(item => visibleDetails(item).flagged);
  const submitItems = outstanding.filter(isSchoolwork);

  countToday.textContent = String(todayItems.length);
  countScheduled.textContent = String(scheduledItems.length);
  countAll.textContent = String(outstanding.length);
  countFlagged.textContent = String(flaggedItems.length);
  countCompleted.textContent = String(completed.length);
  countSubmit.textContent = String(submitItems.length);

  // Update badges for lists
  for (const list of snapshot.organizer.lists) {
    const listActive = outstanding.filter(item => item.extra.listId === list.id).length;
    const badge = document.getElementById(`badge-list-${list.id}`);
    if (badge) badge.textContent = String(listActive);
    const pinnedBadge = document.getElementById(`badge-pinned-${list.id}`);
    if (pinnedBadge) pinnedBadge.textContent = String(listActive);
  }

  // Update badges for groups
  for (const group of snapshot.organizer.groups) {
    const groupListIds = new Set(snapshot.organizer.lists.filter(l => l.groupId === group.id).map(l => l.id));
    const groupActive = outstanding.filter(item => item.extra.listId && groupListIds.has(item.extra.listId)).length;
    const badge = document.getElementById(`badge-group-${group.id}`);
    if (badge) badge.textContent = String(groupActive);
  }
}

function renderSidebarTrees(snapshot: NonNullable<typeof data>): void {
  const outstanding = snapshot.assignments.filter(item => item.status !== 'submitted');
  const pinnedLists = snapshot.organizer.lists.filter(l => l.pinned);
  pinnedSection.hidden = pinnedLists.length === 0;
  pinnedTree.replaceChildren();

  for (const list of pinnedLists) {
    const listActive = outstanding.filter(item => item.extra.listId === list.id).length;
    const row = node('button', 'nav-row', '');
    row.type = 'button';
    row.id = `row-pinned-${list.id}`;
    if (currentView === `list:${list.id}`) row.classList.add('active');
    row.setAttribute('aria-label', `Pinned list: ${list.name}`);

    const left = node('div', 'nav-row-left', '');
    const icon = node('span', '', list.apple ? '📱' : '📌');
    icon.setAttribute('aria-hidden', 'true');
    const titleSpan = node('span', 'nav-row-title', list.name);
    left.append(icon, titleSpan);

    const badge = node('span', 'nav-row-badge', String(listActive));
    badge.id = `badge-pinned-${list.id}`;
    row.append(left, badge);

    row.addEventListener('click', () => selectView(`list:${list.id}`));
    pinnedTree.append(row);
  }

  listsTree.replaceChildren();
  // Render groups
  for (const group of snapshot.organizer.groups) {
    const memberLists = snapshot.organizer.lists.filter(l => !l.pinned && l.groupId === group.id);
    const groupListIds = new Set(memberLists.map(l => l.id));
    const groupActive = outstanding.filter(item => item.extra.listId && groupListIds.has(item.extra.listId)).length;
    const isCollapsed = collapsedGroups.has(group.id);

    const header = node('button', 'group-header', '');
    header.type = 'button';
    header.setAttribute('aria-expanded', String(!isCollapsed));
    header.setAttribute('aria-controls', `group-items-${group.id}`);

    const headerLeft = node('div', 'group-header-left', '');
    const chevron = node('span', 'chevron', isCollapsed ? '▶' : '▼');
    chevron.setAttribute('aria-hidden', 'true');
    const groupTitle = node('span', '', group.name);
    headerLeft.append(chevron, groupTitle);

    const badge = node('span', 'nav-row-badge', String(groupActive));
    badge.id = `badge-group-${group.id}`;
    header.append(headerLeft, badge);

    const itemsBox = node('div', 'group-items', '');
    itemsBox.id = `group-items-${group.id}`;
    if (isCollapsed) itemsBox.style.display = 'none';

    header.addEventListener('click', () => {
      const nowCollapsed = !collapsedGroups.has(group.id);
      if (nowCollapsed) {
        collapsedGroups.add(group.id);
        itemsBox.style.display = 'none';
        chevron.textContent = '▶';
        header.setAttribute('aria-expanded', 'false');
      } else {
        collapsedGroups.delete(group.id);
        itemsBox.style.display = 'flex';
        chevron.textContent = '▼';
        header.setAttribute('aria-expanded', 'true');
      }
    });

    for (const list of memberLists) {
      const listActive = outstanding.filter(item => item.extra.listId === list.id).length;
      const row = node('button', 'nav-row', '');
      row.type = 'button';
      row.style.paddingLeft = '1.3rem';
      row.id = `row-list-${list.id}`;
      if (currentView === `list:${list.id}`) row.classList.add('active');
      row.setAttribute('aria-label', `List: ${list.name}`);

      const left = node('div', 'nav-row-left', '');
      const icon = node('span', '', list.apple ? '📱' : '📋');
      icon.setAttribute('aria-hidden', 'true');
      const titleSpan = node('span', 'nav-row-title', list.name);
      left.append(icon, titleSpan);

      const listBadge = node('span', 'nav-row-badge', String(listActive));
      listBadge.id = `badge-list-${list.id}`;
      row.append(left, listBadge);

      row.addEventListener('click', () => selectView(`list:${list.id}`));
      itemsBox.append(row);
    }

    listsTree.append(header, itemsBox);
  }

  // Render ungrouped unpinned lists
  const ungrouped = snapshot.organizer.lists.filter(l => !l.pinned && l.groupId === null);
  for (const list of ungrouped) {
    const listActive = outstanding.filter(item => item.extra.listId === list.id).length;
    const row = node('button', 'nav-row', '');
    row.type = 'button';
    row.id = `row-list-${list.id}`;
    if (currentView === `list:${list.id}`) row.classList.add('active');
    row.setAttribute('aria-label', `List: ${list.name}`);

    const left = node('div', 'nav-row-left', '');
    const icon = node('span', '', list.apple ? '📱' : '📝');
    icon.setAttribute('aria-hidden', 'true');
    const titleSpan = node('span', 'nav-row-title', list.name);
    left.append(icon, titleSpan);

    const badge = node('span', 'nav-row-badge', String(listActive));
    badge.id = `badge-list-${list.id}`;
    row.append(left, badge);

    row.addEventListener('click', () => selectView(`list:${list.id}`));
    listsTree.append(row);
  }
}

function selectView(view: string): void {
  currentView = view;
  message(pageError, null);

  // Clear active styling
  document.querySelectorAll('.smart-tile').forEach(el => {
    el.classList.remove('active');
    el.setAttribute('aria-pressed', 'false');
  });
  document.querySelectorAll('.nav-row').forEach(el => el.classList.remove('active'));

  if (view === 'today') {
    tileToday.classList.add('active');
    tileToday.setAttribute('aria-pressed', 'true');
  } else if (view === 'scheduled') {
    tileScheduled.classList.add('active');
    tileScheduled.setAttribute('aria-pressed', 'true');
  } else if (view === 'all') {
    tileAll.classList.add('active');
    tileAll.setAttribute('aria-pressed', 'true');
  } else if (view === 'flagged') {
    tileFlagged.classList.add('active');
    tileFlagged.setAttribute('aria-pressed', 'true');
  } else if (view === 'completed') {
    tileCompleted.classList.add('active');
    tileCompleted.setAttribute('aria-pressed', 'true');
  } else if (view === 'submit') {
    tileSubmit.classList.add('active');
    tileSubmit.setAttribute('aria-pressed', 'true');
  } else if (view.startsWith('list:')) {
    const listId = view.slice(5);
    const row = document.getElementById(`row-list-${listId}`);
    if (row) row.classList.add('active');
    const pinned = document.getElementById(`row-pinned-${listId}`);
    if (pinned) pinned.classList.add('active');
  }

  render();
  assignmentScroll.scrollTop = 0;
}

function updateQuickAddState(): void {
  const isPaired = currentView.startsWith('list:') &&
    Boolean(data?.organizer.lists.find(l => `list:${l.id}` === currentView)?.apple);

  if (currentView === 'completed' || currentView.startsWith('review:')) {
    quickAddBox.style.display = 'none';
    add.style.display = 'none';
  } else if (isPaired && !data?.createListIds.includes(currentView.slice(5))) {
    quickAddBox.style.display = 'block';
    quickAddForm.style.display = 'none';
    quickAddNotice.style.display = 'block';
    add.style.display = 'none';

    // Find first PC list to offer as switch target
    const firstPcList = data?.organizer.lists.find(l => !l.apple);
    quickAddNotice.replaceChildren();
    const noticeText = node('span', '', 'Adding from this PC is unavailable. Check pairing and two-way access, then sync with an updated iPhone companion.');
    quickAddNotice.append(noticeText);
    if (firstPcList) {
      const switchBtn = node('button', 'button small', `Switch to ${firstPcList.name} (PC)`);
      switchBtn.type = 'button';
      switchBtn.style.marginLeft = '.5rem';
      switchBtn.addEventListener('click', () => selectView(`list:${firstPcList.id}`));
      quickAddNotice.append(switchBtn);
    }
  } else {
    quickAddBox.style.display = 'block';
    quickAddForm.style.display = 'flex';
    quickAddNotice.style.display = 'none';
    add.style.display = 'inline-flex';

    if (currentView.startsWith('list:')) {
      quickAddList.hidden = true;
      const listId = currentView.slice(5);
      const list = data?.organizer.lists.find(l => l.id === listId);
      if (isPaired && list) {
        quickAddNotice.style.display = 'block';
        quickAddNotice.textContent = 'Send to ' + list.name + ' on next iPhone sync';
      }
      if (list && !list.apple && list.sections.length > 0) {
        quickAddSection.hidden = false;
        const curSec = quickAddSection.value;
        quickAddSection.replaceChildren(
          new Option('No section', ''),
          ...list.sections.map(s => new Option(s.name, s.id)),
        );
        if (list.sections.some(s => s.id === curSec)) quickAddSection.value = curSec;
      } else {
        quickAddSection.hidden = true;
        quickAddSection.replaceChildren();
      }
    } else {
      // In Smart List: expose PC list selector
      const pcLists = data?.organizer.lists.filter(l => !l.apple) ?? [];
      if (pcLists.length > 0) {
        quickAddList.hidden = false;
        const curList = quickAddList.selectedIndex < 0 ? null : quickAddList.value;
        quickAddList.replaceChildren(
          ...pcLists.map(l => new Option(l.name, l.id)),
          new Option('No list (unassigned)', ''),
        );
        if (curList !== null && (curList === '' || pcLists.some(l => l.id === curList))) quickAddList.value = curList;
        else quickAddList.selectedIndex = 0;
        updateQuickAddSections();
      } else {
        quickAddList.hidden = true;
        quickAddList.replaceChildren();
        quickAddSection.hidden = true;
        quickAddSection.replaceChildren();
      }
    }

    if (currentView === 'scheduled') {
      quickAddDate.hidden = false;
      quickAddDate.required = true;
      quickAddCourse.hidden = true;
      quickAddCourse.required = false;
      quickAddInput.placeholder = 'Quick add reminder (choose due date)';
    } else if (currentView === 'submit') {
      quickAddDate.hidden = false;
      quickAddDate.required = false;
      quickAddCourse.hidden = false;
      quickAddCourse.required = true;
      quickAddInput.placeholder = 'Quick add assignment (enter class)';
    } else {
      quickAddDate.hidden = true;
      quickAddDate.required = false;
      quickAddCourse.hidden = true;
      quickAddCourse.required = false;
      const targetName = getTargetListName();
      quickAddInput.placeholder = `Quick add reminder in "${targetName}" (press Enter)`;
    }
  }
}

function updateQuickAddSections(): void {
  const sections = data?.organizer.lists.find(list => !list.apple && list.id === quickAddList.value)?.sections ?? [];
  const selected = quickAddSection.value;
  quickAddSection.hidden = sections.length === 0;
  quickAddSection.replaceChildren(new Option('No section', ''), ...sections.map(section => new Option(section.name, section.id)));
  if (sections.some(section => section.id === selected)) quickAddSection.value = selected;
}

quickAddList.addEventListener('change', updateQuickAddSections);

function getTargetListName(): string {
  if (currentView === 'today') return 'Today';
  if (currentView === 'scheduled') return 'Scheduled';
  if (currentView === 'all') return 'All';
  if (currentView === 'flagged') return 'Flagged';
  if (currentView === 'submit') return 'To submit';
  if (currentView.startsWith('list:')) {
    const list = data?.organizer.lists.find(l => `list:${l.id}` === currentView);
    return list ? list.name : 'List';
  }
  return 'Reminders';
}

function render(): void {
  if (!data) return;
  const snapshot = data;
  const today = snapshot.today;

  updateCounts(snapshot);
  renderSidebarTrees(snapshot);
  updateOrganizer(snapshot.organizer);
  updateQuickAddState();
  add.disabled = false;
  openOrganizer.disabled = false;
  openImport.disabled = false;

  // Update tag filter choices
  const tags = [...new Set(snapshot.assignments.flatMap(item => (item.apple ?? item.extra).tags))].sort();
  const currentTag = tag.value;
  tag.replaceChildren(new Option('Any tag', ''), ...tags.map(v => new Option(v, v)));
  if (tags.includes(currentTag)) tag.value = currentTag;

  let filtered: Assignment[] = [];
  let pageTitle = '';
  let pageSummary = '';
  let isPairedList = false;

  const reviewing = currentView.startsWith('review:');
  filterDetails.hidden = reviewing;
  if (reviewing) {
    const listId = currentView.slice(7);
    const list = snapshot.organizer.lists.find(l => l.id === listId);
    pageTitle = list ? `Review - ${list.name}` : 'Sync review';
    pageSummary = 'Drafts, moves, deletions and sync issues, including completed reminders';
    filtered = snapshot.assignments.filter(item => item.extra.listId === listId && (item.remoteAction || item.creation || item.apple &&
      (item.apple.missingReview || Object.values(item.apple.conflicts).some(Boolean))));
  } else if (currentView === 'today') {
    pageTitle = 'Today';
    pageSummary = 'Due today and overdue reminders';
    filtered = snapshot.assignments.filter(item => item.status !== 'submitted' && (item.details.dueDate === today || (item.details.dueDate !== null && item.details.dueDate < today)));
  } else if (currentView === 'scheduled') {
    pageTitle = 'Scheduled';
    pageSummary = 'All dated upcoming reminders';
    filtered = snapshot.assignments.filter(item => item.status !== 'submitted' && item.details.dueDate !== null);
  } else if (currentView === 'all') {
    pageTitle = 'All';
    pageSummary = 'All active reminders including undated';
    filtered = snapshot.assignments.filter(item => item.status !== 'submitted');
  } else if (currentView === 'flagged') {
    pageTitle = 'Flagged';
    pageSummary = 'Flagged reminders across all lists';
    filtered = snapshot.assignments.filter(item => item.status !== 'submitted' && visibleDetails(item).flagged);
  } else if (currentView === 'completed') {
    pageTitle = 'Completed';
    pageSummary = 'Checked off reminders';
    filtered = snapshot.assignments.filter(item => item.status === 'submitted');
  } else if (currentView === 'submit') {
    pageTitle = 'To submit';
    pageSummary = 'Schoolwork assignments requiring submission';
    filtered = snapshot.assignments.filter(isSchoolwork);
  } else if (currentView.startsWith('list:')) {
    const listId = currentView.slice(5);
    const list = snapshot.organizer.lists.find(l => l.id === listId);
    pageTitle = list ? list.name : 'List';
    isPairedList = Boolean(list?.apple);
    pageSummary = isPairedList ? 'Synced from Apple Reminders' : 'Reminders in this list';
    filtered = snapshot.assignments.filter(item => item.status !== 'submitted' && item.extra.listId === listId);
  }

  // Apply search and filter details
  const query = search.value.trim().toLocaleLowerCase();
  const priorityFilter = rank.value;
  const flagFilter = flag.checked;
  const tagFilter = tag.value;

  const visibleTasks = reviewing ? filtered : filtered.filter(item => {
    const details = visibleDetails(item);
    if (priorityFilter !== 'all' && details.priority !== priorityFilter) return false;
    if (flagFilter && !details.flagged) return false;
    if (tagFilter && !details.tags.includes(tagFilter)) return false;
    if (query && ![
      item.details.title, item.details.course, details.notes, ...details.tags, ...details.links,
      ...details.subtasks.map(t => t.title),
    ].some(v => v.toLocaleLowerCase().includes(query))) return false;
    return true;
  });

  heading.textContent = pageTitle;
  viewCount.textContent = String(visibleTasks.length);
  summary.textContent = pageSummary;

  if (isPairedList) {
    sourceBadgeWrap.replaceChildren();
    const id = currentView.slice(5);
    const status = creationSummary(id);
    const badge = node(status.drafts ? 'button' : 'span', 'source-badge', status.label || 'Paired with iPhone');
    badge.id = 'creation-summary';
    if (status.drafts) badge.addEventListener('click', () => openSyncReview(id));
    sourceBadgeWrap.append(badge);
  } else {
    sourceBadgeWrap.replaceChildren();
  }

  // Empty check
  if (visibleTasks.length === 0) {
    taskContainer.replaceChildren();
    restoreCompletionFocus();
    empty.hidden = false;
    if (reviewing) {
      emptyHeading.textContent = 'No reminders need review';
      emptyDescription.textContent = 'Choose a list in the sidebar to continue.';
      return;
    }
    emptyHeading.textContent = query || priorityFilter !== 'all' || flagFilter || tagFilter
      ? 'No matching reminders'
      : currentView === 'completed'
      ? 'No completed reminders'
      : currentView === 'submit'
      ? 'No assignments to submit'
      : 'No reminders in this view';
    emptyDescription.textContent = query || priorityFilter !== 'all' || flagFilter || tagFilter
      ? 'Try clearing search or filters.'
      : 'Add a reminder to see it here.';
    return;
  }

  empty.hidden = true;
  renderSections(visibleTasks, snapshot);
}

function renderSections(tasks: Assignment[], snapshot: NonNullable<typeof data>): void {
  taskContainer.replaceChildren();

  interface RenderSection {
    id: string;
    name: string;
    tasks: Assignment[];
  }

  const sectionsList: RenderSection[] = [];

  if (currentView.startsWith('review:')) {
    sectionsList.push({ id: currentView, name: 'Sync review', tasks });
  } else if (currentView === 'scheduled') {
    // Group by dueDate sorted chronologically
    const sorted = [...tasks].sort((a, b) => (a.details.dueDate ?? '').localeCompare(b.details.dueDate ?? ''));
    const dateMap = new Map<string, Assignment[]>();
    for (const task of sorted) {
      const secKey = task.details.dueDate ?? 'No date';
      if (!dateMap.has(secKey)) dateMap.set(secKey, []);
      dateMap.get(secKey)!.push(task);
    }
    for (const [dateKey, secTasks] of dateMap.entries()) {
      sectionsList.push({ id: `date:${dateKey}`, name: dateKey, tasks: secTasks });
    }
  } else if (currentView === 'submit') {
    // Strict deadline order per REQ-002: Overdue -> Today -> Tomorrow -> Upcoming -> Undated
    const order: Record<string, number> = { overdue: 1, today: 2, tomorrow: 3, upcoming: 4, undated: 5, submitted: 6 };
    const sorted = [...tasks].sort((a, b) => (order[a.status] || 99) - (order[b.status] || 99));
    sectionsList.push({ id: 'submit-queue', name: 'To submit', tasks: sorted });
  } else if (currentView.startsWith('list:')) {
    const listId = currentView.slice(5);
    const list = snapshot.organizer.lists.find(l => l.id === listId);
    if (list && list.sections.length > 0) {
      // Retain stable section IDs and distinct objects for sections with identical names
      const secMap = new Map<string, RenderSection>();
      for (const sec of list.sections) {
        const item: RenderSection = { id: sec.id, name: sec.name, tasks: [] };
        secMap.set(sec.id, item);
        sectionsList.push(item);
      }
      const generalSection: RenderSection = { id: 'general', name: 'General', tasks: [] };
      for (const task of tasks) {
        const secId = task.extra.sectionId;
        if (secId && secMap.has(secId)) {
          secMap.get(secId)!.tasks.push(task);
        } else {
          generalSection.tasks.push(task);
        }
      }
      if (generalSection.tasks.length > 0) {
        sectionsList.push(generalSection);
      }
    } else {
      sectionsList.push({ id: 'reminders', name: 'Reminders', tasks });
    }
  } else {
    sectionsList.push({ id: 'reminders', name: 'Reminders', tasks });
  }

  for (const section of sectionsList) {
    if (section.tasks.length === 0) continue;
    const isCollapsed = collapsedSections.has(section.id);

    const block = node('div', 'section-block', '');
    const headerBtn = node('button', 'section-header-btn', '');
    headerBtn.type = 'button';
    headerBtn.dataset.sectionId = section.id;
    headerBtn.setAttribute('aria-expanded', String(!isCollapsed));
    headerBtn.setAttribute('aria-label', `Toggle ${section.name} section`);

    const titleWrap = node('span', 'section-title-wrap', '');
    const chevron = node('span', 'chevron', isCollapsed ? '▶' : '▼');
    chevron.setAttribute('aria-hidden', 'true');
    const titleText = node('span', '', section.name);
    titleWrap.append(chevron, titleText);

    const countText = node('span', 'section-count', String(section.tasks.length));
    headerBtn.append(titleWrap, countText);

    const tasksDiv = node('div', 'section-tasks', '');
    if (isCollapsed) tasksDiv.style.display = 'none';

    for (const item of section.tasks) {
      tasksDiv.append(createTaskCard(item, snapshot));
    }

    block.append(headerBtn, tasksDiv);
    taskContainer.append(block);
  }

  restoreCompletionFocus();
}

function restoreCompletionFocus(): void {
  const previous = restoreFocusTarget;
  restoreFocusTarget = null;
  if (!previous?.hadFocus) return;
  const cards = Array.from(taskContainer.querySelectorAll<HTMLElement>('.task-card'))
    .filter(card => card.getClientRects().length > 0);
  const adjacent = cards[Math.min(previous.index, cards.length - 1)];
  const reviewAction = currentView.startsWith('review:')
    ? adjacent?.querySelector<HTMLButtonElement>('.sync-review-action') : null;
  const target = reviewAction ?? adjacent?.querySelector<HTMLButtonElement>('.task-check-btn:not(:disabled)')
    ?? adjacent?.querySelector<HTMLButtonElement>('.button:not(:disabled)')
    ?? assignmentScroll;
  target.focus();
}

function addConflictChoices(body: HTMLElement, item: Assignment): void {
  if (!item.apple) return;
  const { title, deadline, completed, notes, priority } = item.apple.conflicts;
  const paused = !allowFields(item.apple);
  if (paused && (notes || priority)) {
    body.append(node('p', 'task-notes', 'Sync with field review enabled to resolve notes or priority.'));
  }
  const add = (field: string, conflictId: string, pc: string, phone: string): void => {
    const group = node('fieldset', 'sync-conflict', '');
    const compare = field === 'Notes' || field === 'Priority';
    if (compare) group.dataset.field = field.toLowerCase();
    group.append(node('legend', '', field + ' needs review'));
    for (const [choice, label, value] of [['keepPc', 'Keep PC', pc], ['usePhone', 'Use iPhone', phone]] as const) {
      const option = node('div', 'conflict-option', '');
      const button = node('button', 'button small sync-review-action', label);
      button.type = 'button';
      button.setAttribute('aria-label', label + ' ' + field + ' for ' + item.details.title + ': ' + value);
      button.addEventListener('click', () => void mutate(pageError,
        () => api.resolveSyncConflict(item.id, conflictId, choice)));
      const preview = node('span', '', value);
      if (compare) {
        button.setAttribute('aria-label', label + ' ' + field + ' for ' + item.details.title);
        button.disabled = paused;
        preview.tabIndex = 0;
        preview.dir = 'auto';
      }
      option.append(button, preview);
      group.append(option);
    }
    body.append(group);
  };
  if (title) add('Title', title.id, item.details.title, title.phone);
  if (notes) {
    const display = (value: string) => value === '' ? '(Empty)' : value.trim() ? value : '(Whitespace only)\n' + value;
    add('Notes', notes.id, display(item.apple.notes), display(notes.phone));
  }
  if (priority) add('Priority', priority.id, item.apple.priority, priority.phone);
  if (deadline) {
    const format = (date: string | null, time: string | null): string =>
      date ? (time ? date + ' at ' + time.slice(0, 5) : date + ' (all day)') : 'No date';
    add('Deadline', deadline.id, format(item.details.dueDate, item.details.dueTime), format(...deadline.phone));
  }
  if (completed) {
    const label = (done: boolean): string => done ? 'Completed' : 'Open';
    add('Completion', completed.id, label(item.status === 'submitted'), label(completed.phone));
  }
}

function creationSummary(id: string) {
  const rows = data?.assignments.filter(item => item.extra.listId === id) ?? [];
  const drafts = rows.filter(item => item.creation || item.remoteAction);
  const counts = [
    [drafts.filter(item => (item.creation ?? item.remoteAction)?.state === 'queued').length, 'queued'],
    [drafts.filter(item => (item.creation ?? item.remoteAction)?.state === 'sent').length, 'awaiting confirmation'],
    [drafts.filter(item => (item.creation ?? item.remoteAction)?.state === 'review').length, 'need review'],
    [drafts.filter(item => item.creation?.paused).length, 'paused'],
    [rows.filter(item => item.apple && !item.apple.missingReview && !item.apple.revoked && !item.apple.suspended).length, 'linked'],
  ] as const;
  const label = counts.filter(([n]) => n).map(([n, name]) => n + ' ' + name).join(' · ');
  return { drafts: drafts.length, label: drafts.some(item => item.remoteAction) ? 'Review · ' + label : drafts.length ? 'Review drafts · ' + label : label };
}

function creationActions(body: HTMLElement, item: Assignment, snapshot: NonNullable<typeof data>): void {
  const creation = item.creation;
  if (!creation) return;
  const { state, paused, opId } = creation;
  const status = { queued: 'Queued', sent: 'Awaiting confirmation', review: 'Needs review' }[state];
  body.append(node('p', 'field-note creation-status', status + (paused
    ? ' · Paused. Check pairing and two-way access, then sync on iPhone.'
    : state === 'queued' ? ' · Sync on iPhone to send.' : ' · Later edits stay here until linked.')));
  const actions = node('div', 'sync-actions creation-actions', '');
  const resolve = (choice: 'local' | 'link' | 'retry', target: string | null = null) =>
    void mutate(pageError, () => api.resolveCreation(item.id, opId, choice, target));
  const local = node('button', 'button small creation-local sync-review-action', 'Keep PC-only copy');
  local.type = 'button';
  local.addEventListener('click', () => resolve('local'));
  actions.append(local);
  if (state !== 'queued') body.append(node('p', 'field-note', 'Keeping a copy leaves any iPhone reminder in place.'));
  if (state === 'review' && !paused && snapshot.createListIds.includes(item.extra.listId ?? '')) {
    const match = node('select', 'creation-match', '');
    match.setAttribute('aria-label', 'Existing iPhone reminder for ' + item.details.title);
    match.add(new Option('Choose an iPhone reminder', ''));
    for (const row of snapshot.assignments) {
      const a = row.apple;
      if (row.createdOnPc || row.extra.listId !== item.extra.listId || !a?.editable || a.revoked || a.suspended ||
          row.remoteAction || a.recurring || a.missingReview || a.pendingFields.length || Object.values(a.conflicts).some(Boolean)) continue;
      const { title, dueDate, dueTime } = row.details;
      match.add(new Option([title, dueDate ?? 'No date', dueTime?.slice(0, 5),
        row.status === 'submitted' ? 'Completed' : 'Open', row.id.slice(0, 8)].filter(Boolean).join(' · '), row.id));
    }
    if (match.length > 1) {
      const link = node('button', 'button small creation-link sync-review-action', 'Link selected');
      link.type = 'button';
      link.disabled = true;
      match.addEventListener('change', () => { link.disabled = !match.value; });
      link.addEventListener('click', () => { if (match.value) resolve('link', match.value); });
      actions.append(match, link);
    }
    const retry = node('button', 'button small creation-retry sync-review-action', 'Try again');
    retry.type = 'button';
    retry.addEventListener('click', () => {
      const dialog = element('creation-dialog', HTMLDialogElement);
      element('creation-warning', HTMLParagraphElement).textContent =
        'Check your iPhone for “' + item.details.title + '” first. A new attempt can create a duplicate.';
      dialog.returnValue = '';
      dialog.addEventListener('close', () => { if (dialog.returnValue === 'retry') resolve('retry'); }, { once: true });
      dialog.showModal();
    });
    actions.append(retry);
  }
  body.append(actions);
}

const remoteDialog = element('remote-dialog', HTMLDialogElement);
const remoteClose = element('remote-close', HTMLButtonElement);
remoteClose.onclick = () => remoteDialog.close();
remoteDialog.oncancel = event => { if (changing) event.preventDefault(); };

function remoteControls(body: HTMLElement, item: Assignment, snapshot: NonNullable<typeof data>): void {
  const { id, remoteAction: action, apple } = item;
  const lists = snapshot.organizer.lists;
  const destinations = lists.filter(list => list.apple && list.id !== apple?.sourceId &&
    list.id !== item.extra.listId && snapshot.actionListIds.includes(list.id));
  const controls = node('div', 'remote-controls', '');
  function add(name: string, label: string, run: () => void) {
    const button = node('button', 'button small sync-review-action remote-' + name, label);
    button.type = 'button';
    button.onclick = run;
    controls.append(button);
  }

  function confirm(kind: 'delete' | 'move' | 'discard' | 'review') {
    if (changing) return;
    const revision = snapshot.actionRevision;
    const moving = kind === 'move';
    const description = '“' + item.details.title + '” from “' + apple?.listName + '”';
    const submit = element('remote-confirm', HTMLButtonElement);
    const destination = element('remote-destination', HTMLSelectElement);
    const copy = element('remote-copy', HTMLInputElement);
    const error = element('remote-error', HTMLParagraphElement);
    message(error, null);
    element('remote-heading', HTMLHeadingElement).textContent = {
      move: 'Move in Apple Reminders?', delete: 'Delete from Apple Reminders?', discard: 'Discard PC copy?',
      review: 'Stop waiting for confirmation?',
    }[kind];
    element('remote-description', HTMLParagraphElement).textContent = {
      move: 'Move ' + description + ' on the next iPhone sync. Check both lists afterward.',
      delete: 'Delete ' + description + ' on the next iPhone sync. This affects all devices sharing the list and removes the PC entry unless you keep a copy.',
      review: 'Check ' + description + ' on iPhone first. The phone may still finish this action. If you stop waiting, Windows will keep the current record for manual review and ignore later results.',
      discard: 'Remove the local record for ' + description + '? This cannot undo any change on iPhone or send a new request.',
    }[kind];
    element('remote-list', HTMLLabelElement).hidden = !moving;
    element('remote-option', HTMLLabelElement).hidden = kind !== 'delete';
    copy.checked = false;
    destination.replaceChildren(...destinations.map(list => new Option(list.name, list.id)));
    const showTarget = () => {
      element('remote-target', HTMLParagraphElement).textContent = moving
        ? 'Move to “' + destination.selectedOptions[0]?.text + '”' : '';
    };
    destination.onchange = showTarget;
    showTarget();
    submit.textContent = { move: 'Move in Apple Reminders', delete: 'Delete from Apple Reminders',
      discard: 'Discard PC copy', review: 'Review manually' }[kind];
    submit.className = moving ? 'button primary' : 'button danger';
    element('remote-form', HTMLFormElement).onsubmit = async event => {
      event.preventDefault();
      if (changing) return;
      const target = moving ? destination.value : null;
      if (moving && !destinations.some(list => list.id === target)) return;
      submit.disabled = remoteClose.disabled = destination.disabled = copy.disabled = true;
      try {
        const ok = await mutate(error, () => kind === 'discard' || kind === 'review'
          ? api.resolveRemoteAction(id, action!.opId, kind)
          : api.queueRemoteAction(id, revision!, kind, target, kind === 'delete' && copy.checked));
        if (ok) {
          remoteDialog.close();
          assignmentScroll.focus();
        }
      } finally {
        submit.disabled = remoteClose.disabled = destination.disabled = copy.disabled = false;
      }
    };
    remoteDialog.showModal();
  }

  if (!action) {
    if (destinations.length) add('move', 'Move in Apple Reminders…', () => confirm('move'));
    add('delete', 'Delete from Apple Reminders…', () => confirm('delete'));
  } else {
    const operation = action.kind === 'delete'
      ? action.keepCopy ? 'Delete and keep PC copy' : 'Delete from Apple Reminders'
      : 'Move to “' + (lists.find(list => list.id === action.destinationId)?.name ?? 'unavailable list') + '”';
    const note = {
      queued: 'Queued. Sync on iPhone to send.',
      sent: 'Sent. Waiting for confirmation. Sync again on iPhone.',
      review: 'Needs review. Check Apple Reminders on iPhone first. Keep a separate PC-only copy or discard the local record. Neither option changes Apple Reminders.',
    }[action.state];
    body.append(node('p', 'remote-status', operation + ' · ' + note));
    if (action.state === 'queued') add('cancel', 'Cancel queued action', () =>
      void mutate(pageError, () => api.resolveRemoteAction(id, action.opId, 'cancel')));
    if (action.state === 'sent') add('review', 'Review manually…', () => confirm('review'));
    if (action.state === 'review') {
      add('keep', 'Keep PC-only copy', () =>
        void mutate(pageError, () => api.resolveRemoteAction(id, action.opId, 'keepCopy')));
      add('discard', 'Discard PC copy…', () => confirm('discard'));
    }
  }
  if (controls.childElementCount) body.append(controls);
}

function createTaskCard(item: Assignment, snapshot: NonNullable<typeof data>): HTMLElement {
  const { details: { title, course, dueDate, dueTime }, apple, extra } = item;
  const isApple = Boolean(apple);
  const isSubmitted = item.status === 'submitted';

  const card = node('div', `task-card${isSubmitted ? ' completed' : ''}`, '');
  card.id = `task-card-${item.id}`;

  // Checkbox button
  const isReadOnlyApple = isApple && !apple?.editable;
  const checkBtn = node('button', `task-check-btn${isReadOnlyApple ? ' readonly-check' : ''}`, isSubmitted ? '✓' : '');
  checkBtn.type = 'button';
  checkBtn.dataset.taskId = item.id;
  const locked = apple?.revoked || apple?.suspended;
  const recovery = apple?.suspended
    ? 'Reopen Schoolwork when the iPhone pairing registry is available.'
    : 'Pair and sync this list again to make changes or review PC edits.';
  if (item.remoteAction) {
    checkBtn.disabled = true;
    checkBtn.setAttribute('aria-label', 'Sync action pending for ' + title);
  } else if (locked) {
    checkBtn.disabled = true;
    checkBtn.title = recovery;
    checkBtn.setAttribute('aria-label', `Read-only: ${title} (${apple?.suspended ? 'sync unavailable' : 'pairing revoked'})`);
  } else if (apple?.conflicts.completed) {
    checkBtn.disabled = true;
    checkBtn.title = 'Choose a completion value on this reminder first';
    checkBtn.setAttribute('aria-label', checkBtn.title);
  } else if (isReadOnlyApple) {
    checkBtn.disabled = true;
    checkBtn.setAttribute('aria-disabled', 'true');
    const reason = apple?.missingReview ? 'This reminder is missing from the paired list' : apple?.recurring ? 'Recurring Apple reminders are read-only on Windows' : 'Enable Two-Way Sync in the iPhone companion to edit this reminder';
    checkBtn.title = `Synced from iPhone · ${reason}`;
    checkBtn.setAttribute('aria-label', `Synced from iPhone: ${title} (${reason})`);
  } else {
    checkBtn.setAttribute('aria-label', `${isSubmitted ? 'Mark uncompleted' : 'Mark completed'}: ${title}`);
  }

  // Task body
  const body = node('div', 'task-body', '');
  const titleLine = node('div', 'task-title-line', '');

  const details = visibleDetails(item);
  if (details.priority === 'high') {
    const badge = node('span', 'priority-badge', '!!!');
    titleLine.append(badge);
  } else if (details.priority === 'medium') {
    const badge = node('span', 'priority-badge', '!!');
    badge.style.color = '#f57c00';
    titleLine.append(badge);
  } else if (details.priority === 'low') {
    const badge = node('span', 'priority-badge', '!');
    badge.style.color = '#1976d2';
    titleLine.append(badge);
  }

  const titleSpan = node('span', 'task-title', title);
  titleLine.append(titleSpan);

  if (details.flagged) {
    const flagSpan = node('span', 'flag-icon', '🚩');
    flagSpan.setAttribute('aria-label', 'Flagged');
    titleLine.append(flagSpan);
  }
  body.append(titleLine);

  if (details.notes) {
    const notesDiv = node('div', 'task-notes', details.notes);
    body.append(notesDiv);
  }

  // Meta line
  const metaLine = node('div', 'task-meta-line', '');
  if (course.trim()) {
    metaLine.append(node('span', 'meta-pill', course));
  }

  if (dueDate) {
    let dueClass = '';
    if (dueDate < snapshot.today) dueClass = ' overdue';
    else if (dueDate === snapshot.today) dueClass = ' today';
    const dueLabel = dueTime ? `${dueDate} at ${dueTime.slice(0, 5)}` : dueDate;
    metaLine.append(node('span', `meta-pill due${dueClass}`, `⏰ ${dueLabel}`));
  } else {
    metaLine.append(node('span', 'meta-pill', 'No date'));
  }

  if (isApple) {
    metaLine.append(node('span', 'meta-pill apple-readonly', `📱 ${apple!.listName}`));
    if (apple!.missingReview) {
      metaLine.append(node('span', 'meta-pill pending-sync', 'Missing from iPhone list'));
    } else if (apple!.pendingFields && apple!.pendingFields.length > 0) {
      metaLine.append(node('span', 'meta-pill pending-sync', '⏳ Pending sync'));
    }
  } else {
    const placement = snapshot.organizer.lists.find(l => l.id === extra.listId);
    if (placement) {
      const secName = placement.sections.find(s => s.id === extra.sectionId)?.name;
      metaLine.append(node('span', 'meta-pill', secName ? `${placement.name} · ${secName}` : placement.name));
    }
  }

  for (const t of details.tags) {
    metaLine.append(node('span', 'meta-pill tag', `#${t}`));
  }

  for (const link of details.links) {
    const linkEl = node('a', 'link-pill', `🔗 ${link}`);
    linkEl.href = link;
    linkEl.target = '_blank';
    linkEl.rel = 'noreferrer';
    metaLine.append(linkEl);
  }
  body.append(metaLine);
  if (!locked && (item.remoteAction || (item.actionEligible && apple?.sourceId && snapshot.actionRevision && !item.creation && !apple.missingReview))) {
    card.classList.add('field-review', 'remote-card');
    remoteControls(body, item, snapshot);
    if (item.remoteAction) {
      card.append(checkBtn, body);
      return card;
    }
  }
  creationActions(body, item, snapshot);
  if (item.createdOnPc && apple && !locked && !apple.missingReview && !apple.pendingFields.length && !Object.values(apple.conflicts).some(Boolean)) {
    metaLine.append(node('span', 'meta-pill creation-status', 'Confirmed on iPhone'));
  }
  if (!locked) {
    if (apple?.conflicts.notes || apple?.conflicts.priority) card.classList.add('field-review');
    addConflictChoices(body, item);
  }

  // Subtasks
  if (details.subtasks.length > 0) {
    const subtaskBox = node('div', 'subtask-box', '');
    for (const st of details.subtasks) {
      const stRow = node('div', `subtask-row${st.completed ? ' done' : ''}`, '');
      stRow.append(node('span', '', st.completed ? '☑' : '☐'), node('span', '', st.title));
      subtaskBox.append(stRow);
    }
    body.append(subtaskBox);
  }

  if (locked) {
    metaLine.append(node('span', 'meta-pill revoked', apple?.suspended ? 'Sync unavailable · Read-only' : 'Revoked · Read-only'));
    body.append(node('p', 'task-notes', recovery));
    card.append(checkBtn, body);
    return card;
  }

  // Row action buttons
  const actions = node('div', 'card-actions', '');
  const reviewId = apple?.missingReview;
  if (reviewId) {
    body.append(node('p', 'task-notes',
      'Your PC edits are still here. Keep this reminder as a separate PC task or discard it.'));
    const keep = node('button', 'button small sync-review-action', 'Keep PC-only copy');
    keep.type = 'button';
    keep.addEventListener('click', () => void mutate(pageError,
      () => api.resolveMissingReminder(item.id, reviewId, 'keepCopy')));
    actions.append(keep);
  } else {
    const editBtn = node('button', 'button small', isReadOnlyApple ? 'PC settings' : 'Edit');
    editBtn.type = 'button';
    editBtn.setAttribute('aria-label', isReadOnlyApple ? `Edit PC settings for ${title}` : `Edit ${title}`);
    editBtn.addEventListener('click', () => openEditor(item));
    actions.append(editBtn);
  }

  const deleteBtn = node('button', 'button small', reviewId ? 'Discard PC edits' : item.actionEligible ? 'Delete from PC' : 'Delete');
  deleteBtn.type = 'button';
  if (reviewId) deleteBtn.classList.add('sync-review-action');
  deleteBtn.setAttribute('aria-label', (reviewId ? 'Discard PC edits for ' : item.actionEligible ? 'Delete from PC only: ' : 'Delete ') + title);
  deleteBtn.addEventListener('click', () => {
    if (changing) return;
    deleting = item;
    deleteHeading.textContent = reviewId ? 'Discard PC edits?' : 'Delete assignment?';
    confirmDelete.textContent = reviewId ? 'Discard PC edits' : item.actionEligible ? 'Delete from PC' : 'Delete assignment';
    deleteDescription.textContent = reviewId
      ? 'This removes the retained reminder and its edits from this PC. Any reminder on your iPhone stays in place.'
      : isApple
        ? `Delete “${title}” from this PC? If it’s still on your iPhone, the next sync will add it back. To disconnect the whole list, open iPhone Sync and choose Revoke pairing.`
        : `“${title}” and its reminders will be permanently removed from Schoolwork.`;
    message(deleteError, null);
    deleteDialog.showModal();
  });
  if (!item.creation || item.creation.state === 'queued') actions.append(deleteBtn);

  card.append(checkBtn, body, actions);
  return card;
}

// Container event delegation for in-place section collapsing and completion toggling
taskContainer.addEventListener('click', event => {
  const target = event.target as Element | null;
  if (!target) return;

  const checkBtn = target.closest<HTMLButtonElement>('.task-check-btn');
  if (checkBtn && !checkBtn.disabled) {
    const taskId = checkBtn.dataset.taskId;
    if (taskId && data) {
      const task = data.assignments.find(a => a.id === taskId);
      if (task && !task.remoteAction && (!task.apple || task.apple.editable)) {
        const card = checkBtn.closest<HTMLElement>('.task-card');
        const cards = Array.from(taskContainer.querySelectorAll('.task-card'));
        const index = card ? cards.indexOf(card) : -1;
        const hadFocus = document.activeElement === checkBtn || (card ? card.contains(document.activeElement) : false);
        if (hadFocus && index >= 0) {
          restoreFocusTarget = { index, hadFocus: true };
        }
        void mutate(pageError, () => api.setSubmitted(task.id, task.status !== 'submitted'));
      }
    }
    return;
  }

  const secBtn = target.closest<HTMLButtonElement>('.section-header-btn');
  if (secBtn) {
    const secId = secBtn.dataset.sectionId;
    if (secId) {
      const nowCollapsed = !collapsedSections.has(secId);
      if (nowCollapsed) collapsedSections.add(secId);
      else collapsedSections.delete(secId);

      const parentBlock = secBtn.closest('.section-block');
      const tasksEl = parentBlock ? parentBlock.querySelector<HTMLElement>('.section-tasks') : null;
      const chevronEl = secBtn.querySelector<HTMLElement>('.chevron');
      if (tasksEl) tasksEl.style.display = nowCollapsed ? 'none' : 'flex';
      if (chevronEl) chevronEl.textContent = nowCollapsed ? '▶' : '▼';
      secBtn.setAttribute('aria-expanded', String(!nowCollapsed));
    }
  }
});

function update(snapshot: NonNullable<typeof data>): void {
  const changed = !data || snapshot.today !== data.today || snapshot.actionRevision !== data.actionRevision ||
    JSON.stringify(snapshot.actionListIds) !== JSON.stringify(data.actionListIds) ||
    JSON.stringify(snapshot.assignments) !== JSON.stringify(data.assignments) ||
    JSON.stringify(snapshot.organizer) !== JSON.stringify(data.organizer);
  data = snapshot;
  if (changed) render();
}

async function refresh(): Promise<void> {
  if (changing || loading || document.hidden) {
    queuedRefresh = true;
    return;
  }
  queuedRefresh = false;
  loading = true;
  const current = version;
  try {
    const snapshot = await api.snapshot();
    if (current === version) update(snapshot);
  } catch (error) {
    if (current === version) {
      if (!data) summary.textContent = 'Assignments unavailable';
      message(pageError, errorText(error));
    }
  } finally {
    loading = false;
    if (queuedRefresh && !document.hidden && !changing) {
      void refresh();
    }
  }
}

async function mutate(
  output: HTMLElement,
  apply: () => ReturnType<typeof api.snapshot>,
): Promise<boolean> {
  if (changing) return false;
  changing = true;
  const reviewActions = taskContainer.querySelectorAll<HTMLButtonElement>('button.sync-review-action');
  const focusedReview = currentView.startsWith('review:') && taskContainer.contains(document.activeElement)
    ? document.activeElement?.closest('.task-card') : null;
  reviewActions.forEach(button => { button.disabled = true; });
  version++;
  message(output, null);
  try {
    const snapshot = await apply();
    if (focusedReview?.isConnected && (document.activeElement === document.body || focusedReview.contains(document.activeElement))) {
      const index = Array.from(taskContainer.querySelectorAll('.task-card')).indexOf(focusedReview);
      restoreFocusTarget = { index, hadFocus: true };
    }
    update(snapshot);
    return true;
  } catch (error) {
    message(output, errorText(error));
    return false;
  } finally {
    changing = false;
    reviewActions.forEach(button => { button.disabled = false; });
    if (queuedRefresh && !document.hidden && !loading) {
      void refresh();
    }
  }
}

// In-place Quick Add submit handler adhering to DD-047
quickAddForm.addEventListener('submit', async event => {
  event.preventDefault();
  if (!data || changing) return;
  const val = quickAddInput.value.trim();
  if (!val) return;

  let targetListId: string | null = null;
  let targetSectionId: string | null = null;
  let targetCourse = '';
  let targetDueDate: string | null = null;
  let isFlagged = false;

  if (currentView === 'today') {
    targetDueDate = data.today;
  } else if (currentView === 'scheduled') {
    if (!quickAddDate.value) {
      message(pageError, 'Choose a due date for Scheduled.');
      quickAddDate.focus();
      return;
    }
    targetDueDate = quickAddDate.value;
  } else if (currentView === 'flagged') {
    isFlagged = true;
  } else if (currentView === 'submit') {
    const c = quickAddCourse.value.trim();
    if (!c || c.toLowerCase() === 'personal') {
      message(pageError, 'Enter a class name (other than Personal) for schoolwork.');
      quickAddCourse.focus();
      return;
    }
    targetCourse = c;
    targetDueDate = quickAddDate.value || null;
  } else if (currentView.startsWith('list:')) {
    targetListId = currentView.slice(5);
    targetSectionId = quickAddSection.value || null;
  }

  // If in Smart List, resolve destination PC list
  if (!currentView.startsWith('list:')) {
    targetListId = quickAddList.value || null;
    targetSectionId = quickAddSection.value || null;
  }

  const draft: Draft = {
    title: val,
    course: targetCourse,
    dueDate: targetDueDate,
    dueTime: null,
    reminders: 'both',
  };

  const extra: TaskDetails = {
    listId: targetListId,
    sectionId: targetSectionId,
    notes: '',
    tags: [],
    flagged: isFlagged,
    priority: 'none',
    links: [],
    subtasks: [],
  };

  quickAddBtn.disabled = true;
  const paired = data.organizer.lists.some(l => l.apple && l.id === targetListId);
  const saved = await mutate(pageError, () => paired ? api.queueCreation(draft, extra) : api.save(null, draft, extra));
  quickAddBtn.disabled = false;
  if (saved) {
    quickAddInput.value = '';
    if (quickAddDate) quickAddDate.value = '';
    if (quickAddCourse) quickAddCourse.value = '';
  }
});

const appleNotes = element('apple-notes', HTMLTextAreaElement);
const applePriority = element('apple-priority', HTMLSelectElement);

function allowFields(apple: AppleDetails): boolean {
  return Boolean(apple.sourceId && apple.fieldEditable && apple.editable && !apple.recurring &&
    !apple.suspended && !apple.revoked && !apple.missingReview);
}

function openAppleFields(apple?: AppleDetails | null): void {
  element('apple-fields', HTMLDivElement).hidden = !apple;
  appleNotes.value = apple?.notes ?? '';
  applePriority.value = apple?.priority ?? 'none';
  const editable = apple && allowFields(apple);
  appleNotes.readOnly = !editable || Boolean(apple?.conflicts.notes);
  applePriority.disabled = !editable || Boolean(apple?.conflicts.priority);
  element('apple-notes-help', HTMLParagraphElement).hidden = appleNotes.readOnly;
  if (!apple) return;
  for (const field of ['notes', 'priority'] as const) {
    element('apple-' + field + '-status', HTMLSpanElement).textContent =
      apple.conflicts[field] ? 'Needs review' : !editable ? 'Read-only' :
        apple.pendingFields.includes(field) ? 'Pending sync' : '';
  }
}

function readAppleFields(apple?: AppleDetails | null): FieldEdits | undefined {
  if (!apple?.sourceId || !allowFields(apple)) return;
  const edits: FieldEdits = { sourceId: apple.sourceId };
  // Textareas expose LF even for CRLF input. Keep the exact snapshot as the stale-edit guard.
  const value = appleNotes.value;
  if (!apple.conflicts.notes && value !== apple.notes.replace(/\r\n?/g, '\n')) {
    if (value.includes('\0') || new TextEncoder().encode(value).length > 32768) {
      appleNotes.focus();
      throw new Error('Notes must fit in 32,768 UTF-8 bytes and contain no null characters.');
    }
    edits.notes = { original: apple.notes, value };
  }
  if (!apple.conflicts.priority && applePriority.value !== apple.priority) {
    edits.priority = { original: apple.priority, value: priority(applePriority.value) };
  }
  return edits.notes || edits.priority ? edits : undefined;
}

function openEditor(item?: Assignment): void {
  if (!data || changing || item?.remoteAction || item?.apple?.revoked || item?.apple?.suspended || item?.apple?.missingReview) return;
  editing = item;
  const linked = Boolean(item?.apple);
  const readOnlyApple = linked && !item?.apple?.editable;
  editorHeading.textContent = readOnlyApple ? 'Edit PC settings' : item ? 'Edit reminder' : 'Add reminder';
  title.value = item?.details.title ?? '';
  course.value = item?.details.course ?? '';
  dueDate.value = item ? item.details.dueDate ?? '' : (currentView === 'today' ? data.today : '');
  dueTime.value = item?.details.dueTime?.slice(0, 5) ?? '';
  reminders.value = item?.details.reminders ?? 'both';

  const defaultList = currentView.startsWith('list:') ? currentView.slice(5) : '';
  taskEditor.open(data.organizer, item, defaultList, data.createListIds);
  openAppleFields(item?.apple);

  title.readOnly = readOnlyApple || Boolean(item?.apple?.conflicts.title);
  dueDate.readOnly = readOnlyApple || Boolean(item?.apple?.conflicts.deadline);
  dueTime.readOnly = dueDate.readOnly;
  if (readOnlyApple) {
    const note = item?.apple?.recurring
      ? 'Recurring Apple reminders are read-only on Windows.'
      : 'Update the title, deadline, and completion on your iPhone, or enable Two-Way Sync in the companion.';
    message(appleEditNote, note);
  } else if (item?.apple && Object.values(item.apple.conflicts).some(Boolean)) {
    message(appleEditNote, 'Choose between the PC and iPhone values on the reminder to resolve the conflict.');
  } else if (linked) {
    const hasPending = Boolean(item?.apple?.pendingFields && item.apple.pendingFields.length > 0);
    message(appleEditNote, hasPending ? 'Saved on this PC. Pending sync.' : 'Edits are saved on this PC.');
  } else {
    message(appleEditNote, null);
  }
  updateDeadlineControls();
  message(editorError, null);
  editor.showModal();
}

function updateDeadlineControls(): void {
  if (!dueDate.value) dueTime.value = '';
  dueTime.disabled = !dueDate.value;
  reminders.disabled = !dueDate.value;
  reminderNote.textContent = dueDate.value
    ? '7 p.m. the day before and 8 a.m. on the due day, or at the deadline if it’s earlier.'
    : 'Reminders begin once you set a due date.';
}

function closeEditor(): void {
  if (!changing) editor.close();
}

function showAutostart(enabled: boolean): void {
  startsAtLogin = enabled;
  autostart.disabled = false;
  autostart.textContent = enabled ? 'Disable reminders at sign-in' : 'Enable reminders at sign-in';
  startupStatus.textContent = enabled ? 'On at sign-in' : 'Off at sign-in';
}

// Smart tiles click handlers
tileToday.addEventListener('click', () => selectView('today'));
tileScheduled.addEventListener('click', () => selectView('scheduled'));
tileAll.addEventListener('click', () => selectView('all'));
tileFlagged.addEventListener('click', () => selectView('flagged'));
tileCompleted.addEventListener('click', () => selectView('completed'));
tileSubmit.addEventListener('click', () => selectView('submit'));

// Filters input handlers
for (const filter of [search, rank, tag, flag]) {
  filter.addEventListener('input', () => {
    assignmentScroll.scrollTop = 0;
    render();
  });
}

dueDate.addEventListener('input', updateDeadlineControls);
add.addEventListener('click', () => openEditor());

cancelDelete.addEventListener('click', () => deleteDialog.close());
deleteDialog.addEventListener('cancel', event => { if (changing) event.preventDefault(); });
deleteDialog.addEventListener('close', () => { deleting = null; });

element('delete-form', HTMLFormElement).addEventListener('submit', async event => {
  event.preventDefault();
  const item = deleting;
  if (!item || changing) return;
  confirmDelete.disabled = true;
  cancelDelete.disabled = true;
  try {
    const reviewId = item.apple?.missingReview;
    if (await mutate(deleteError, () => reviewId
      ? api.resolveMissingReminder(item.id, reviewId, 'discard')
      : api.deleteAssignment(item.id))) {
      deleteDialog.close();
      if (currentView.startsWith('review:')) assignmentScroll.focus();
    }
  } finally {
    confirmDelete.disabled = false;
    cancelDelete.disabled = false;
  }
});

element('cancel', HTMLButtonElement).addEventListener('click', closeEditor);
element('close-editor', HTMLButtonElement).addEventListener('click', closeEditor);
editor.addEventListener('cancel', event => {
  if (changing) event.preventDefault();
});

form.addEventListener('submit', async event => {
  event.preventDefault();
  let extra: ReturnType<typeof taskEditor.read>;
  let fieldEdits: FieldEdits | undefined;
  try {
    extra = taskEditor.read();
    fieldEdits = readAppleFields(editing?.apple);
  } catch (error) {
    message(editorError, errorText(error));
    return;
  }
  const draft: Draft = {
    title: title.value,
    course: course.value,
    dueDate: dueDate.value || null,
    dueTime: dueDate.value && dueTime.value ? `${dueTime.value.slice(0, 5)}:00` : null,
    reminders: reminderChoice(reminders.value),
  };
  save.disabled = true;
  const context = editing ? {
    original: editing.details,
    originalEarlyAlert: editing.extra.earlyAlert ?? null,
    scope: taskEditor.scope(),
    ...(fieldEdits ? { fieldEdits } : {}),
  } : undefined;
  const paired = !editing && data?.organizer.lists.some(l => l.apple && l.id === extra?.listId);
  const saved = await mutate(editorError, () => paired && extra ? api.queueCreation(draft, extra) : api.save(editing?.id ?? null, draft, extra, context));
  save.disabled = false;
  if (saved) {
    editor.close();
  }
});

autostart.addEventListener('click', async () => {
  if (startsAtLogin === null) return;
  autostart.disabled = true;
  try {
    showAutostart(await api.setAutostart(!startsAtLogin));
  } catch (error) {
    startupStatus.textContent = errorText(error);
    autostart.disabled = false;
  }
});

void api.autostartStatus().then(showAutostart).catch((error: unknown) => {
  autostart.textContent = 'Sign-in setting unavailable';
  startupStatus.textContent = errorText(error);
});

setupReminderImport(mutate);
const updateOrganizer = setupOrganizer(mutate);
function openSyncReview(id: string): void {
  const view = `review:${id}`;
  collapsedSections.delete(view);
  selectView(view);
  assignmentScroll.focus();
  void refresh();
}

const refreshSync = setupPhoneSync(mutate, () => void refresh(), openSyncReview, creationSummary);

// Sync committed listener with queuing and surfaced error reporting
void listen('schoolwork-sync-committed', () => {
  if (changing || loading || document.hidden) {
    queuedRefresh = true;
  } else {
    void refresh();
  }
  refreshSync();
}).catch((error: unknown) => {
  console.error('Failed to register sync event listener:', error);
  message(pageError, errorText(error));
});

// Mouse wheel handler allowing .sidebar-scroll
window.addEventListener('wheel', event => {
  if (event.ctrlKey) return;
  if (!(event.target instanceof Element) || !event.target.closest('#assignment-scroll, .sidebar-scroll, dialog[open]')) {
    event.preventDefault();
  }
}, { passive: false });

void refresh();
window.addEventListener('focus', () => {
  if (queuedRefresh || !data) void refresh();
});
document.addEventListener('visibilitychange', () => {
  if (!document.hidden && (queuedRefresh || !data)) void refresh();
});
window.setInterval(() => void refresh(), 5000);
