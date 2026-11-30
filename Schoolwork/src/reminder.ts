import './styles.css';
import { api, type Notice } from './bridge';
import { deadline, element, errorText, message, node, statusBadge } from './ui';

const list = element('notices', HTMLUListElement);
const heading = element('reminder-heading', HTMLHeadingElement);
const dismiss = element('dismiss', HTMLButtonElement);
const open = element('open-assignments', HTMLButtonElement);
const error = element('error', HTMLParagraphElement);
let notices: Notice[] = [];
let pending = false;
let loading = false;
let version = 0;

function render(next: Notice[]): void {
  if (JSON.stringify(next) !== JSON.stringify(notices)) {
    notices = next;
    heading.textContent = next.some(notice => notice.startup) ? 'Urgent submissions' : 'Submission reminders';
    list.replaceChildren(...next.map(notice => {
      const item = node('li', '', '');
      item.append(statusBadge(notice.status), node('h2', '', notice.title),
        node('p', 'course', notice.course), deadline(notice.token.dueDate, notice.token.dueTime));
      return item;
    }));
  }
  dismiss.disabled = pending || !notices.length;
  open.disabled = pending || !notices.length;
}

async function refresh(): Promise<void> {
  if (pending || loading) return;
  loading = true;
  const current = version;
  try {
    const snapshot = await api.snapshot();
    if (current === version) render(snapshot.notices);
  } catch (cause) {
    if (current === version) message(error, errorText(cause));
  } finally {
    loading = false;
  }
}

async function resolve(showAssignments: boolean): Promise<void> {
  if (pending) return;
  pending = true;
  version++;
  message(error, null);
  render(notices);
  try {
    const snapshot = await api.dismiss(notices.map(item => item.token), showAssignments);
    render(snapshot.notices);
  } catch (cause) {
    message(error, errorText(cause));
  } finally {
    pending = false;
    render(notices);
  }
}

dismiss.addEventListener('click', () => void resolve(false));
open.addEventListener('click', () => void resolve(true));
void refresh();
window.addEventListener('focus', () => void refresh());
document.addEventListener('visibilitychange', () => void refresh());
window.setInterval(() => void refresh(), 2500);
