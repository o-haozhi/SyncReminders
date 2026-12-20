import { invoke } from '@tauri-apps/api/core';

export type ReminderChoice = 'none' | 'dayBefore' | 'dueDay' | 'both';
export type Slot = 'dayBefore' | 'dueDay' | 'early';
export type Status = 'overdue' | 'today' | 'tomorrow' | 'upcoming' | 'undated' | 'submitted';
export type RecurrenceFrequency = 'daily' | 'weekly' | 'monthly' | 'yearly';

export interface RecurrenceRule {
  frequency: RecurrenceFrequency;
  interval: number;
  endDate?: string | null;
}

export type EarlyUnit = 'minutes' | 'hours' | 'days';

export interface EarlyAlert {
  amount: number;
  unit: EarlyUnit;
}

export type EditScope = 'thisOccurrence' | 'thisAndFuture';

export interface Draft {
  title: string;
  course: string;
  dueDate: string | null;
  dueTime: string | null;
  reminders: ReminderChoice;
}

interface RemoteAction {
  opId: string;
  kind: 'delete' | 'move';
  state: 'queued' | 'sent' | 'review';
  destinationId: string | null;
  keepCopy: boolean;
}

export interface Assignment {
  actionEligible: boolean;
  remoteAction: RemoteAction | undefined;
  id: string;
  details: Draft;
  status: Status;
  createdOnPc?: boolean;
  creation?: undefined | { opId: string; state: 'queued' | 'sent' | 'review'; paused: boolean };
  apple: AppleDetails | null;
  extra: TaskDetails;
}

export type Priority = 'none' | 'low' | 'medium' | 'high';

export interface TaskDetails {
  listId: string | null;
  sectionId: string | null;
  notes: string;
  tags: string[];
  flagged: boolean;
  priority: Priority;
  links: string[];
  subtasks: { title: string; completed: boolean }[];
  recurrence?: RecurrenceRule | null;
  seriesId?: string | null;
  anchorDate?: string | null;
  earlyAlert?: EarlyAlert | null;
}

interface NamedEntity {
  id: string;
  name: string;
}

export interface OrganizerList extends NamedEntity {
  groupId: string | null;
  pinned: boolean;
  apple: boolean;
  sections: NamedEntity[];
}

export interface Organizer {
  groups: NamedEntity[];
  lists: OrganizerList[];
}

export type OrganizerAction =
  | { kind: 'addGroup'; name: string }
  | { kind: 'renameGroup'; id: string; name: string }
  | { kind: 'addList'; name: string; groupId: string | null }
  | { kind: 'renameList'; id: string; name: string }
  | { kind: 'setListGroup'; id: string; groupId: string | null }
  | { kind: 'setPinned'; id: string; pinned: boolean }
  | { kind: 'moveList'; id: string; up: boolean }
  | { kind: 'addSection'; listId: string; name: string }
  | { kind: 'renameSection'; listId: string; id: string; name: string };

interface FieldConflict<T> {
  id: string;
  phone: T;
}

export interface FieldEdits {
  sourceId: string;
  notes?: { original: string; value: string };
  priority?: { original: Priority; value: Priority };
}

export interface AppleDetails {
  revoked: boolean;
  suspended: boolean;
  missingReview: string | null;
  conflicts: {
    title: FieldConflict<string> | null;
    deadline: FieldConflict<[string | null, string | null]> | null;
    completed: FieldConflict<boolean> | null;
    notes: FieldConflict<string> | null;
    priority: FieldConflict<Priority> | null;
  };
  listName: string;
  notes: string;
  flagged: boolean;
  priority: Priority;
  fieldEditable: boolean;
  sourceId: string | null;
  tags: string[];
  subtasks: string[];
  recurring: boolean;
  editable: boolean;
  pendingFields: string[];
}

export interface ReminderToken {
  id: string;
  dueDate: string;
  dueTime: string | null;
  slots: Slot[];
  earlyAlert: EarlyAlert | null;
}

export interface Notice {
  token: ReminderToken;
  startup: boolean;
  title: string;
  course: string;
  status: Status;
}

interface Snapshot {
  actionRevision: string | null;
  actionListIds: string[];
  createListIds: string[];
  today: string;
  assignments: Assignment[];
  notices: Notice[];
  organizer: Organizer;
}

interface SyncSource {
  id: string;
  name: string;
}

export interface SyncSettings {
  enabled: boolean;
  listening: boolean;
  message: string;
  hostname: string;
  address: string;
  port: number;
  certificatePath: string | null;
  sources: SyncSource[];
  last: {
    sourceId: string;
    listName: string;
    calendarBound: boolean;
    twoWay: boolean;
    pendingCount: number;
    createCount: number;
    createReviewCount: number;
    conflictCount: number;
    missingCount: number;
    receipt: {
      added: number;
      updated: number;
      unchanged: number;
      deleted: number;
      committedAt: string;
    };
  }[];
  pending: {
    sourceId: string;
    listName: string;
    deliveryId: string;
    revision: string;
    matchesCount: number;
    detail: string;
  }[];
}

export type ImportStatus = 'add' | 'update' | 'unchanged' | 'review' | 'skip';

interface ImportMatch {
  id: string;
  details: Draft;
  submitted: boolean;
}

export interface ImportRow {
  row: number;
  title: string;
  details: Draft | null;
  submitted: boolean | null;
  status: ImportStatus;
  issue: string | null;
  previous: ImportMatch | null;
  matches: ImportMatch[];
}

interface ImportPreview {
  revision: string;
  rows: ImportRow[];
}

export interface ImportChoice {
  row: number;
  action: { kind: 'add' | 'skip' } | { kind: 'update'; id: string };
}

function invalid(field: string): never {
  throw new Error(`Schoolwork received invalid data for ${field}.`);
}

function object(value: unknown, field: string): Record<string, unknown> {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return invalid(field);
  return value as Record<string, unknown>;
}

function text(value: unknown, field: string): string {
  return typeof value === 'string' && value.trim() ? value : invalid(field);
}

function string(value: unknown, field: string): string {
  return typeof value === 'string' ? value : invalid(field);
}

function count(value: unknown, field: string): number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value : invalid(field);
}

function list(value: unknown, field: string): unknown[] {
  return Array.isArray(value) ? value : invalid(field);
}

function date(value: unknown): string {
  if (typeof value !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(value)) return invalid('date');
  const parsed = new Date(value + 'T00:00:00Z');
  return Number.isFinite(parsed.getTime()) && parsed.toISOString().startsWith(value) ? value : invalid('date');
}

function time(value: unknown): string | null {
  if (value === null) return null;
  return typeof value === 'string' && /^(?:[01]\d|2[0-3]):[0-5]\d:00$/.test(value) ? value : invalid('time');
}

function id(value: unknown): string {
  return typeof value === 'string' && /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i.test(value)
    ? value : invalid('assignment ID');
}

function status(value: unknown): Status {
  switch (value) {
    case 'overdue': case 'today': case 'tomorrow': case 'upcoming': case 'undated': case 'submitted': return value;
    default: return invalid('assignment status');
  }
}

function slot(value: unknown): Slot {
  return value === 'dayBefore' || value === 'dueDay' || value === 'early' ? value : invalid('reminder time');
}

export function reminderChoice(value: unknown): ReminderChoice {
  return value === 'none' || value === 'both' || value === 'dayBefore' || value === 'dueDay' ? value : invalid('reminder choice');
}

function draft(raw: unknown): Draft {
  const details = object(raw, 'assignment details');
  return {
    title: text(details.title, 'title'),
    course: string(details.course, 'class'),
    dueDate: details.dueDate === null ? null : date(details.dueDate),
    dueTime: time(details.dueTime),
    reminders: reminderChoice(details.reminders),
  };
}

function creation(raw: unknown): Assignment['creation'] {
  if (raw == null) return undefined;
  const value = object(raw, 'creation');
  const state = value.state;
  if (state !== 'queued' && state !== 'sent' && state !== 'review') invalid('creation state');
  return { state, opId: text(value.opId, 'operation'), paused: boolean(value.paused, 'paused') };
}

function remoteAction(raw: unknown): RemoteAction | undefined {
  if (raw == null) return undefined;
  const value = object(raw, 'remote action');
  const { kind, state } = value;
  if (kind !== 'delete' && kind !== 'move') invalid('action kind');
  if (state !== 'queued' && state !== 'sent' && state !== 'review') invalid('action state');
  const destinationId = optionalId(value.destinationId === undefined ? null : value.destinationId);
  const keepCopy = boolean(value.keepCopy, 'keep PC copy');
  if (kind === 'delete' ? destinationId !== null : !destinationId || keepCopy) invalid('action options');
  return { kind, state, destinationId, keepCopy, opId: id(value.opId) };
}

function assignment(raw: unknown): Assignment {
  const item = object(raw, 'assignment');
  return {
    id: id(item.id), status: status(item.status), details: draft(item.details),
    actionEligible: item.actionEligible === undefined ? false : boolean(item.actionEligible, 'action eligibility'),
    remoteAction: remoteAction(item.remoteAction),
    createdOnPc: boolean(item.createdOnPc ?? false, 'creation origin'),
    creation: creation(item.creation), apple: appleDetails(item.apple), extra: taskDetails(item.extra),
  };
}

export function priority(value: unknown): Priority {
  switch (value) {
    case 'none': case 'low': case 'medium': case 'high': return value;
    default: return invalid('priority');
  }
}

function optionalId(value: unknown): string | null {
  return value === null ? null : id(value);
}

function recurrenceRule(raw: unknown): RecurrenceRule | null {
  if (raw === null || raw === undefined) return null;
  const val = object(raw, 'recurrence rule');
  const freq = text(val.frequency, 'frequency');
  if (freq !== 'daily' && freq !== 'weekly' && freq !== 'monthly' && freq !== 'yearly') {
    invalid('recurrence frequency');
  }
  return {
    frequency: freq,
    interval: count(val.interval, 'recurrence interval'),
    endDate: val.endDate ? date(val.endDate) : null,
  };
}

function earlyAlert(raw: unknown): EarlyAlert | null {
  if (raw === null || raw === undefined) return null;
  const val = object(raw, 'early alert');
  const unit = text(val.unit, 'early alert unit');
  if (unit !== 'minutes' && unit !== 'hours' && unit !== 'days') {
    invalid('early alert unit');
  }
  return {
    amount: count(val.amount, 'early alert amount'),
    unit,
  };
}

function taskDetails(raw: unknown): TaskDetails {
  const details = object(raw, 'task details');
  return {
    listId: optionalId(details.listId),
    sectionId: optionalId(details.sectionId),
    notes: string(details.notes, 'notes'),
    tags: list(details.tags, 'tags').map(tag => text(tag, 'tag')),
    flagged: boolean(details.flagged, 'flag'),
    priority: priority(details.priority),
    links: list(details.links, 'links').map(link => text(link, 'link')),
    subtasks: list(details.subtasks, 'subtasks').map(rawTask => {
      const task = object(rawTask, 'subtask');
      return { title: text(task.title, 'subtask title'), completed: boolean(task.completed, 'subtask completion') };
    }),
    recurrence: recurrenceRule(details.recurrence),
    seriesId: optionalId(details.seriesId ?? null),
    anchorDate: details.anchorDate ? date(details.anchorDate) : null,
    earlyAlert: earlyAlert(details.earlyAlert),
  };
}

function named(raw: unknown): NamedEntity {
  const entity = object(raw, 'named list, group or section');
  return { id: id(entity.id), name: text(entity.name, 'name') };
}

function organizer(raw: unknown): Organizer {
  const value = object(raw, 'organizer');
  return {
    groups: list(value.groups, 'groups').map(named),
    lists: list(value.lists, 'lists').map(rawList => {
      const item = object(rawList, 'list');
      return {
        ...named(item),
        groupId: optionalId(item.groupId),
        pinned: boolean(item.pinned, 'pinned list'),
        apple: boolean(item.apple, 'Apple list'),
        sections: list(item.sections, 'sections').map(named),
      };
    }),
  };
}

function fieldConflict<T>(raw: unknown, decode: (value: unknown) => T): FieldConflict<T> | null {
  if (raw == null) return null;
  const conflict = object(raw, 'field conflict');
  return { id: id(conflict.id), phone: decode(conflict.phone) };
}

function conflictDeadline(value: unknown): [string | null, string | null] {
  const parts = list(value, 'conflicting deadline');
  if (parts.length !== 2) return invalid('conflicting deadline');
  return [parts[0] === null ? null : date(parts[0]), time(parts[1])];
}

function appleDetails(raw: unknown): AppleDetails | null {
  if (raw === null || raw === undefined) return null;
  const value = object(raw, 'Apple reminder details');
  const conflicts = object(value.conflicts ?? {}, 'sync conflicts');
  return {
    revoked: boolean(value.revoked ?? false, 'revoked pairing'),
    suspended: boolean(value.suspended ?? false, 'unavailable pairing registry'),
    missingReview: optionalId(value.missingReview ?? null),
    conflicts: {
      title: fieldConflict(conflicts.title, phone => text(phone, 'iPhone title')),
      deadline: fieldConflict(conflicts.deadline, conflictDeadline),
      completed: fieldConflict(conflicts.completed, phone => boolean(phone, 'iPhone completion')),
      notes: fieldConflict(conflicts.notes, phone => string(phone, 'iPhone notes')),
      priority: fieldConflict(conflicts.priority, priority),
    },
    listName: text(value.listName, 'Apple list name'),
    notes: string(value.notes, 'notes'),
    flagged: boolean(value.flagged, 'flag'),
    priority: priority(value.priority),
    fieldEditable: boolean(value.fieldEditable ?? false, 'Apple field editing'),
    sourceId: optionalId(value.sourceId ?? null),
    tags: list(value.tags, 'tags').map(tag => text(tag, 'tag')),
    subtasks: list(value.subtasks, 'subtasks').map(task => text(task, 'subtask')),
    recurring: boolean(value.recurring ?? false, 'Apple reminder recurrence'),
    editable: boolean(value.editable ?? false, 'Apple reminder editable flag'),
    pendingFields: list(value.pendingFields ?? [], 'pending fields').map(field => text(field, 'pending field')),
  };
}

function notice(raw: unknown): Notice {
  const item = object(raw, 'reminder');
  const token = object(item.token, 'reminder details');
  return {
    startup: boolean(item.startup, 'startup reminder'),
    title: text(item.title, 'title'),
    course: string(item.course, 'class'),
    status: status(item.status),
    token: { id: id(token.id), dueDate: date(token.dueDate), dueTime: time(token.dueTime), slots: list(token.slots, 'reminder times').map(slot), earlyAlert: earlyAlert(token.earlyAlert) },
  };
}

function decodeSnapshot(raw: unknown): Snapshot {
  const value = object(raw, 'assignment list');
  return {
    actionRevision: value.actionRevision === undefined ? null : id(value.actionRevision),
    actionListIds: value.actionListIds === undefined ? [] : list(value.actionListIds, 'action lists').map(id),
    createListIds: list(value.createListIds ?? [], 'creation destinations').map(id),
    today: date(value.today),
    assignments: list(value.assignments, 'assignments').map(assignment),
    notices: list(value.notices, 'reminders').map(notice),
    organizer: organizer(value.organizer),
  };
}

function boolean(value: unknown, field = 'sign-in setting'): boolean {
  return typeof value === 'boolean' ? value : invalid(field);
}

function importStatus(value: unknown): ImportStatus {
  switch (value) {
    case 'add': case 'update': case 'unchanged': case 'review': case 'skip': return value;
    default: return invalid('import status');
  }
}

function importMatch(raw: unknown): ImportMatch {
  const item = object(raw, 'match');
  return { id: id(item.id), details: draft(item.details), submitted: boolean(item.submitted, 'completion state') };
}

function decodeImportPreview(raw: unknown): ImportPreview {
  const value = object(raw, 'import preview');
  return {
    revision: id(value.revision),
    rows: list(value.rows, 'import rows').map(rawRow => {
      const item = object(rawRow, 'import row');
      if (typeof item.row !== 'number' || !Number.isSafeInteger(item.row) || item.row < 1) return invalid('row number');
      return {
        row: item.row,
        title: text(item.title, 'reminder title'),
        details: item.details === null ? null : draft(item.details),
        submitted: item.submitted === null ? null : boolean(item.submitted, 'completion state'),
        status: importStatus(item.status),
        issue: item.issue === null ? null : text(item.issue, 'import issue'),
        previous: item.previous === null ? null : importMatch(item.previous),
        matches: list(item.matches, 'possible matches').map(importMatch),
      };
    }),
  };
}

function decodeSyncSource(raw: unknown): SyncSource {
  const source = object(raw, 'paired list');
  return { id: id(source.id), name: text(source.name, 'list name') };
}

function decodeSyncSettings(raw: unknown): SyncSettings {
  const settings = object(raw, 'sync settings');
  return {
    enabled: boolean(settings.enabled, 'sync enabled'),
    listening: boolean(settings.listening, 'receiver status'),
    message: string(settings.message, 'sync message'),
    hostname: string(settings.hostname, 'hostname'),
    address: string(settings.address, 'address'),
    port: count(settings.port, 'port'),
    certificatePath: settings.certificatePath === null ? null : text(settings.certificatePath, 'certificate path'),
    sources: list(settings.sources, 'paired lists').map(decodeSyncSource),
    last: list(settings.last, 'recent syncs').map(rawStatus => {
      const status = object(rawStatus, 'source sync status');
      const receipt = object(status.receipt, 'sync receipt');
      return {
        sourceId: id(status.sourceId),
        listName: text(status.listName, 'list name'),
        calendarBound: boolean(status.calendarBound, 'calendar binding'),
        twoWay: boolean(status.twoWay, 'two-way mode'),
        createCount: count(status.createCount ?? 0, 'pending creations'),
        createReviewCount: count(status.createReviewCount ?? 0, 'creation reviews'),
        pendingCount: count(status.pendingCount, 'pending reminders'),
        conflictCount: count(status.conflictCount, 'conflicted reminders'),
        missingCount: count(status.missingCount, 'missing reminders'),
        receipt: {
          added: count(receipt.added, 'added count'),
          updated: count(receipt.updated, 'updated count'),
          unchanged: count(receipt.unchanged, 'unchanged count'),
          deleted: count(receipt.deleted, 'deleted count'),
          committedAt: text(receipt.committedAt, 'sync time'),
        },
      };
    }),
    pending: list(settings.pending, 'pending syncs').map(rawPending => {
      const pending = object(rawPending, 'legacy link review');
      return {
        sourceId: id(pending.sourceId),
        listName: text(pending.listName, 'list name'),
        deliveryId: text(pending.deliveryId, 'delivery ID'),
        revision: id(pending.revision),
        matchesCount: count(pending.matchesCount, 'match count'),
        detail: string(pending.detail, 'review details'),
      };
    }),
  };
}

export const api = {
  queueCreation: async (details: Draft, extra: TaskDetails) =>
    decodeSnapshot(await invoke('queue_creation', { details, extra })),
  resolveCreation: async (id: string, opId: string, choice: 'local' | 'link' | 'retry', targetId: string | null) =>
    decodeSnapshot(await invoke('resolve_creation', { id, opId, choice, targetId })),
  queueRemoteAction: async (id: string, revision: string, kind: RemoteAction['kind'], destinationId: string | null, keepCopy: boolean) =>
    decodeSnapshot(await invoke('queue_remote_action', { id, revision, kind, destinationId, keepCopy })),
  resolveRemoteAction: async (id: string, opId: string, choice: 'cancel' | 'review' | 'keepCopy' | 'discard') =>
    decodeSnapshot(await invoke('resolve_remote_action', { id, opId, choice })),
  snapshot: async () => decodeSnapshot(await invoke('snapshot')),
  save: async (id: string | null, details: Draft, extra?: TaskDetails, context?: {
    original: Draft; originalEarlyAlert: EarlyAlert | null; scope: EditScope;
    fieldEdits?: FieldEdits;
  }) =>
    decodeSnapshot(await invoke('save', { id, details, extra, context })),
  organize: async (action: OrganizerAction) => decodeSnapshot(await invoke('organize', { action })),
  setSubmitted: async (id: string, submitted: boolean) => decodeSnapshot(await invoke('set_submitted', { id, submitted })),
  resolveMissingReminder: async (id: string, reviewId: string, choice: 'keepCopy' | 'discard') =>
    decodeSnapshot(await invoke('resolve_missing_reminder', { id, reviewId, choice })),
  resolveSyncConflict: async (id: string, conflictId: string, choice: 'keepPc' | 'usePhone') =>
    decodeSnapshot(await invoke('resolve_sync_conflict', { id, conflictId, choice })),
  deleteAssignment: async (id: string) => decodeSnapshot(await invoke('delete_assignment', { id })),
  previewImport: async (list: string, content: string) => decodeImportPreview(await invoke('preview_apple_reminders', { list, content })),
  importReminders: async (list: string, content: string, revision: string, choices: ImportChoice[]) =>
    decodeSnapshot(await invoke('import_apple_reminders', { list, content, revision, choices })),
  dismiss: async (tokens: ReminderToken[], open: boolean) => decodeSnapshot(await invoke('dismiss_reminders', { tokens, open })),
  autostartStatus: async () => boolean(await invoke('autostart_status')),
  setAutostart: async (enabled: boolean) => boolean(await invoke('set_autostart', { enabled })),
  syncSettings: async () => decodeSyncSettings(await invoke('sync_settings')),
  configureSync: (enabled: boolean, hostname: string, address: string, port: number) =>
    invoke<void>('configure_sync', { enabled, hostname, address, port }),
  pairSource: async (name: string) => {
    const result = object(await invoke('pair_source', { name }), 'pairing details');
    return { ...decodeSyncSource(result), token: text(result.token, 'pairing token') };
  },
  issueCompanionPairing: async (name: string) => {
    const pairing = object(await invoke('issue_companion_pairing', { name }), 'companion pairing');
    const certificate = list(pairing.certificate, 'receiver certificate').map(byte => {
      if (typeof byte !== 'number' || !Number.isInteger(byte) || byte < 0 || byte > 255) {
        return invalid('receiver certificate');
      }
      return byte;
    });
    return {
      version: 1,
      host: text(pairing.host, 'receiver address'),
      port: count(pairing.port, 'receiver port'),
      list: text(pairing.list, 'list name'),
      code: text(pairing.code, 'pairing code'),
      certificate: btoa(String.fromCharCode(...certificate)),
    };
  },
  revokeSource: (id: string) => invoke<void>('revoke_source', { id }),
  acceptSyncLinks: (id: string, deliveryId: string, revision: string) =>
    invoke<void>('accept_sync_links', { id, deliveryId, revision }),
  migrateV2: async () => decodeSnapshot(await invoke('migrate_v2')),
};
