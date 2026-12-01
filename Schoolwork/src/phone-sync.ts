import { api, type SyncSettings } from './bridge';
import { element, errorText, message, node } from './ui';
import { renderQRCodeSVG } from './qr';

type Mutate = (output: HTMLElement, apply: typeof api.snapshot) => Promise<boolean>;

export function setupPhoneSync(mutate: Mutate, refreshAssignments: () => void): () => void {
  const dialog = element('sync-dialog', HTMLDialogElement);
  const status = element('sync-receiver-status', HTMLParagraphElement);
  const error = element('sync-error', HTMLParagraphElement);
  const config = element('sync-config', HTMLFormElement);
  const hostname = element('sync-hostname', HTMLInputElement);
  const address = element('sync-address', HTMLInputElement);
  const port = element('sync-port', HTMLInputElement);
  const enable = element('enable-sync', HTMLButtonElement);
  const pause = element('pause-sync', HTMLButtonElement);
  const certificate = element('sync-certificate', HTMLDivElement);
  const certificatePath = element('sync-certificate-path', HTMLInputElement);
  const pairForm = element('pair-form', HTMLFormElement);
  const pairList = element('pair-list', HTMLInputElement);
  const pair = element('pair-source', HTMLButtonElement);
  const shortcut = element('pair-shortcut', HTMLButtonElement);
  const companion = element('pair-companion', HTMLDivElement);
  const pairingData = element('pair-payload', HTMLInputElement);
  const credentials = element('pair-credentials', HTMLDivElement);
  const qrContainer = element('pair-qr-container', HTMLDivElement);
  const credentialsName = element('pair-credentials-name', HTMLHeadingElement);
  const token = element('pair-token', HTMLInputElement);
  const ticketUrl = element('pair-ticket-url', HTMLInputElement);
  const syncUrl = element('pair-sync-url', HTMLInputElement);
  const sourceList = element('sync-sources', HTMLUListElement);
  const review = element('review-sync-section', HTMLElement);
  const pendingList = element('sync-pending', HTMLUListElement);
  const migrate = element('migrate-v2', HTMLButtonElement);
  let settings: SyncSettings | null = null;
  let busy = false;
  let loading = false;
  let statusRevision = '';

  function clearCredentials(): void {
    credentials.hidden = true;
    qrContainer.replaceChildren();
    companion.hidden = true;
    pairingData.value = '';
    credentialsName.textContent = '';
    token.value = '';
    ticketUrl.value = '';
    syncUrl.value = '';
  }

  function updateControls(): void {
    enable.disabled = busy || !settings;
    pause.disabled = busy;
    pair.disabled = busy || !settings?.listening;
    shortcut.disabled = pair.disabled;
    migrate.disabled = busy;
    sourceList.querySelectorAll('button').forEach(button => { button.disabled = busy; });
    pendingList.querySelectorAll<HTMLButtonElement>('button[data-approvable]').forEach(button => { button.disabled = busy; });
  }

  function render(next: SyncSettings): void {
    status.textContent = next.message || (next.listening ? 'Ready to sync' : 'Sync is paused');
    enable.textContent = next.enabled ? 'Save receiver settings' : 'Enable sync';
    pause.hidden = !next.enabled;
    certificate.hidden = !next.certificatePath;
    certificatePath.value = next.certificatePath ?? '';
    review.hidden = next.pending.length === 0;
    const revision = JSON.stringify([next.sources, next.last, next.pending]);
    if (revision === statusRevision) {
      updateControls();
      return;
    }
    statusRevision = revision;
    sourceList.replaceChildren(...next.sources.map(source => {
      const row = node('li', '', '');
      row.append(node('strong', '', source.name));
      const last = next.last.find(item => item.sourceId === source.id)?.receipt;
      if (last) {
        const committed = new Date(last.committedAt);
        const time = Number.isNaN(committed.valueOf()) ? last.committedAt : committed.toLocaleString();
        row.append(node('p', 'field-note', `Last successful sync ${time}`));
        row.append(node('p', 'field-note', `${last.added} added · ${last.updated} updated · ${last.unchanged} unchanged · ${last.deleted} deleted`));
      }
      const revoke = node('button', 'button', 'Revoke pairing');
      revoke.type = 'button';
      revoke.setAttribute('aria-label', `Revoke pairing for ${source.name}`);
      revoke.addEventListener('click', () => void run(async () => {
        await api.revokeSource(source.id);
        clearCredentials();
      }));
      row.append(revoke);
      return row;
    }));
    pendingList.replaceChildren(...next.pending.map(pending => {
      const row = node('li', '', '');
      row.append(node('strong', '', pending.listName), node('p', 'legacy-detail', pending.detail));
      if (pending.matchesCount > 0) {
        const accept = node('button', 'button primary', `Link ${pending.matchesCount} existing reminders`);
        accept.type = 'button';
        accept.dataset.approvable = '';
        accept.addEventListener('click', () => void run(() => api.acceptSyncLinks(
          pending.sourceId, pending.deliveryId, pending.revision,
        )));
        row.append(accept);
      }
      return row;
    }));
    updateControls();
  }

  async function load(populate: boolean): Promise<void> {
    if (!dialog.open || loading || busy) return;
    loading = true;
    try {
      const next = await api.syncSettings();
      if (!dialog.open || busy) return;
      settings = next;
      if (populate) {
        hostname.value = next.hostname;
        address.value = next.address;
        port.value = String(next.port || 8443);
      }
      render(next);
    } catch (problem) {
      if (dialog.open) message(error, errorText(problem));
    } finally {
      loading = false;
    }
  }

  async function run(action: () => Promise<unknown>, populate = false): Promise<void> {
    if (busy) return;
    busy = true;
    updateControls();
    message(error, null);
    try {
      await action();
      refreshAssignments();
    } catch (problem) {
      message(error, errorText(problem));
    } finally {
      busy = false;
      updateControls();
      await load(populate);
    }
  }

  element('open-sync', HTMLButtonElement).addEventListener('click', () => {
    message(error, null);
    dialog.showModal();
    void load(true);
  });
  element('close-sync', HTMLButtonElement).addEventListener('click', () => {
    if (!busy) {
      clearCredentials();
      dialog.close();
    }
  });
  dialog.addEventListener('cancel', event => {
    if (busy) event.preventDefault();
    else clearCredentials();
  });
  dialog.addEventListener('close', clearCredentials);
  config.addEventListener('submit', event => {
    event.preventDefault();
    void run(() => api.configureSync(true, hostname.value.trim(), address.value.trim(), port.valueAsNumber), true);
  });
  pause.addEventListener('click', () => {
    const current = settings;
    if (current) void run(() => api.configureSync(false, current.hostname, current.address, current.port), true);
  });
  pairForm.addEventListener('submit', event => {
    event.preventDefault();
    const current = settings;
    const name = pairList.value.trim();
    if (!current?.listening || !name) return;
    void run(async () => {
      clearCredentials();
      if (event.submitter !== shortcut) {
        const payload = JSON.stringify(await api.issueCompanionPairing(name));
        qrContainer.innerHTML = await renderQRCodeSVG(payload);
        pairingData.value = payload;
        companion.hidden = false;
        return;
      }
      const paired = await api.pairSource(name);
      const base = `https://${current.hostname}:${current.port}`;
      credentialsName.textContent = paired.name;
      token.value = paired.token;
      ticketUrl.value = `${base}/v1/sync-ticket`;
      syncUrl.value = `${base}/v1/sync-text`;
      credentials.hidden = false;
      pairList.value = '';
      token.focus();
      token.select();
    });
  });
  for (const input of [certificatePath, pairingData, token, ticketUrl, syncUrl]) {
    input.addEventListener('focus', () => input.select());
  }
  migrate.addEventListener('click', () => void run(async () => {
    if (await mutate(error, api.migrateV2)) status.textContent = 'Schoolwork 2.4.2 data copied.';
  }));

  const refresh = () => { void load(false); };
  window.setInterval(refresh, 3000);
  return refresh;
}
