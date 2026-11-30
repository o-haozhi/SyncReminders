import type { Status } from './bridge';

export function element<T extends HTMLElement>(id: string, kind: new () => T): T {
  const result = document.getElementById(id);
  if (!(result instanceof kind)) throw new Error(`Missing interface element: ${id}`);
  return result;
}

export function node<K extends keyof HTMLElementTagNameMap>(tag: K, className: string, content: string): HTMLElementTagNameMap[K] {
  const result = document.createElement(tag);
  result.className = className;
  result.textContent = content;
  return result;
}

const statusNames: Record<Status, string> = {
  overdue: 'Overdue',
  today: 'Due today',
  tomorrow: 'Due tomorrow',
  upcoming: 'Upcoming',
  undated: 'No due date',
  submitted: 'Submitted',
};
const shortDate = new Intl.DateTimeFormat(undefined, { weekday: 'short', month: 'short', day: 'numeric', year: 'numeric', timeZone: 'UTC' });
const shortTime = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit', timeZone: 'UTC' });

export function statusBadge(status: Status): HTMLElement {
  return node('span', `status ${status}`, statusNames[status]);
}

export function deadline(date: string | null, time: string | null): HTMLElement {
  if (date === null) return node('span', 'deadline', 'No due date');
  let label = shortDate.format(new Date(`${date}T00:00:00Z`));
  if (time) label += ` · ${shortTime.format(new Date(`${date}T${time}Z`))}`;
  const result = node('time', 'deadline', label);
  result.dateTime = time ? `${date}T${time}` : date;
  return result;
}

export function message(output: HTMLElement, value: string | null): void {
  output.textContent = value ?? '';
  output.hidden = value === null;
}

export function errorText(error: unknown): string {
  if (error instanceof Error) return error.message;
  return typeof error === 'string' ? error : 'Schoolwork could not complete that action.';
}
