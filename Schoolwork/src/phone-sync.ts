import { api, type SyncSettings } from './bridge';
import { element, errorText, message, node } from './ui';
import { renderQRCodeSVG } from './qr';

type Mutate = (output: HTMLElement, apply: typeof api.snapshot) => Promise<boolean>;

export function setupPhoneSync(mutate: Mutate, refreshAssignments: () => void, reviewList: (id: string) => void, creationSummary: (id: string) => { drafts: number; label: string }): () => void {
  const dialog = element('sync-dialog', HTMLDialogElement);
  const status = element('sync-receiver-status', HTMLParagraphElement);
  const error = element('sync-error', HTMLParagraphElement);
  const config = element('sync-config', HTMLFormElement);
  const receiver = element('receiver-settings', HTMLDetailsElement);
  const addList = element('add-sync-list', HTMLButtonElement);
  const hidePairing = element('hide-pairing', HTMLButtonElement);
  const confirmDialog = element('sync-confirm', HTMLDialogElement);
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
  const shortcutNote = element('pair-shortcut-note', HTMLParagraphElement);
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
  let requestId = 0;
  let loadError = false;
  let statusRevision = '';
  let expiry: number | undefined;

  function confirmChange(title: string, note: string, action: string): Promise<boolean> {
    element('sync-confirm-title', HTMLHeadingElement).textContent = title;
    element('sync-confirm-note', HTMLParagraphElement).textContent = note;
    element('sync-confirm-action', HTMLButtonElement).textContent = action;
    confirmDialog.returnValue = '';
    confirmDialog.showModal();
    return new Promise(resolve => {
      confirmDialog.addEventListener('close', () => resolve(confirmDialog.returnValue === 'confirm'), { once: true });
    });
  }

  function clearCredentials(): void {
    window.clearTimeout(expiry);
    hidePairing.hidden = true;
    credentials.hidden = true;
    qrContainer.replaceChildren();
    companion.hidden = true;
    pairingData.value = '';
    credentialsName.textContent = '';
    token.value = '';
    ticketUrl.value = '';
    syncUrl.value = '';
  }

  function calendarBound(current: SyncSettings | null, name: string): boolean {
    return current?.last.some(item => item.listName === name && item.calendarBound) ?? false;
  }

  function updateControls(): void {
    enable.disabled = busy || !settings;
    pause.disabled = busy || !settings;
    addList.disabled = busy || !settings;
    pairList.readOnly = busy;
    pair.disabled = busy || !settings?.listening;
    const bound = calendarBound(settings, pairList.value.trim());
    shortcut.disabled = pair.disabled || bound;
    shortcutNote.hidden = !bound;
    migrate.disabled = busy;
    sourceList.querySelectorAll('button').forEach(button => {
      button.disabled = busy || !settings || (button.dataset.action === 'pair' && !settings.listening);
    });
    pendingList.querySelectorAll<HTMLButtonElement>('button[data-approvable]').forEach(button => { button.disabled = busy; });
  }

  function startPairing(name: string): void {
    if (!settings?.listening) {
      receiver.open = true;
      address.focus();
      return;
    }
    clearCredentials();
    pairList.value = name;
    updateControls();
    pairList.focus();
    pairForm.scrollIntoView({ block: 'center' });
  }

  function render(next: SyncSettings): void {
    const summary = next.message || (next.listening ? 'Ready to sync' : 'Sync is paused');
    if (status.textContent !== summary) status.textContent = summary;
    addList.textContent = next.listening ? 'Pair a list' : 'Set up receiver';
    enable.textContent = next.enabled ? 'Save receiver settings' : 'Enable sync';
    pause.hidden = !next.enabled;
    certificate.hidden = !next.certificatePath;
    if (certificatePath.value !== (next.certificatePath ?? '')) certificatePath.value = next.certificatePath ?? '';
    review.hidden = next.pending.length === 0;
    const revision = JSON.stringify([next.sources, next.last, next.pending]);
    if (revision === statusRevision) {
      updateControls();
      return;
    }
    statusRevision = revision;
    const focused = document.activeElement;
    const focusId = focused instanceof HTMLButtonElement && sourceList.contains(focused) ? focused.id : '';
    const histories = new Map(next.last.map(item => [item.sourceId, item]));
    const active = new Set(next.sources.map(source => source.id));
    const retained = next.last.filter(item => !active.has(item.sourceId))
      .map(item => ({ id: item.sourceId, name: item.listName }));
    const lists = [...next.sources, ...retained];
    element('sync-guidance', HTMLParagraphElement).hidden = !lists.length;
    sourceList.replaceChildren(...lists.map(source => {
      const row = node('li', 'sync-card', '');
      const history = histories.get(source.id);
      const revoked = !active.has(source.id);
      const mode = revoked ? 'Revoked · Read-only' : history?.twoWay ? 'Two-way' : 'One-way · iPhone to PC';
      const header = node('div', 'sync-line', '');
      header.append(node('h4', '', source.name), node('span', revoked ? 'sync-mode revoked' : 'sync-mode', mode));
      row.append(header);
      const last = history?.receipt;
      if (last) {
        const committed = new Date(last.committedAt);
        const time = Number.isNaN(committed.valueOf()) ? last.committedAt : committed.toLocaleString();
        row.append(node('p', 'sync-time', `Last successful sync · ${time}`));
        row.append(node('p', 'field-note', `${last.added} added · ${last.updated} updated · ${last.unchanged} unchanged · ${last.deleted} deleted`));
      } else {
        row.append(node('p', 'sync-time', 'No successful sync yet. Sync this list on iPhone.'));
      }
      const pending = history?.pendingCount ?? 0;
      const conflicts = history?.conflictCount ?? 0;
      const missing = history?.missingCount ?? 0;
      const counts = node('p', 'sync-counts', '');
      for (const [amount, label] of [[pending, 'pending'], [conflicts, 'with conflicts'], [missing, 'missing']] as const) {
        counts.append(node('span', amount ? 'needs-attention' : '', `${amount} ${label}`));
      }
      const creation = creationSummary(source.id);
      if (!creation.drafts && (history?.createCount || history?.createReviewCount)) {
        counts.append(node('span', 'needs-attention', history.createCount + ' drafts · ' + history.createReviewCount + ' need review'));
      }
      if (creation.label) counts.append(node('span', '', creation.label));
      row.append(counts);
      if (revoked) {
        row.append(node('p', 'field-note', 'Pair the same list again to resume syncing. The PC copy is retained.'));
      } else if (pending && !conflicts && !missing) {
        row.append(node('p', 'field-note', history?.twoWay ? 'Sync on iPhone to confirm PC edits.' : 'PC edits are saved here until two-way sync resumes.'));
      }
      const actions = node('div', 'sync-actions', '');
      if (creation.drafts || history?.createReviewCount || (!revoked && (conflicts || missing))) {
        const button = node('button', 'button small', 'Review');
        button.id = `review-${source.id}`;
        button.dataset.action = 'review';
        button.type = 'button';
        button.setAttribute('aria-label', `Review reminders for ${source.name}`);
        button.addEventListener('click', () => {
          clearCredentials();
          dialog.close();
          reviewList(source.id);
        });
        actions.append(button);
      }
      const replace = node('button', 'button small', revoked ? 'Pair again' : 'Replace pairing');
      replace.id = `pair-${source.id}`;
      replace.dataset.action = 'pair';
      replace.type = 'button';
      replace.setAttribute('aria-label', `${replace.textContent} for ${source.name}`);
      replace.addEventListener('click', () => startPairing(source.name));
      actions.append(replace);
      if (!revoked) {
        const revoke = node('button', 'button small revoke', 'Revoke pairing');
        revoke.id = `revoke-${source.id}`;
        revoke.type = 'button';
        revoke.setAttribute('aria-label', `Revoke pairing for ${source.name}`);
        revoke.addEventListener('click', async () => {
          if (!await confirmChange(`Revoke “${source.name}”?`,
            'The current connection will stop. Windows will keep this list and any pending work read-only. Apple reminders and other lists are unaffected.',
            'Revoke pairing')) return;
          await run(async () => {
            await api.revokeSource(source.id);
            clearCredentials();
          });
          document.getElementById(replace.id)?.focus();
        });
        actions.append(revoke);
      }
      row.append(actions);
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
    if (focusId) (document.getElementById(focusId) ?? addList).focus({ preventScroll: true });
  }

  async function load(populate: boolean): Promise<void> {
    if (!dialog.open || busy) return;
    const request = ++requestId;
    try {
      const next = await api.syncSettings();
      if (!dialog.open || busy || request !== requestId) return;
      if (loadError) message(error, null);
      loadError = false;
      settings = next;
      if (populate) {
        receiver.open = !next.listening;
        hostname.value = next.hostname;
        address.value = next.address;
        port.value = String(next.port || 8443);
      }
      render(next);
    } catch (problem) {
      if (!dialog.open || request !== requestId) return;
      settings = null;
      status.textContent = 'Unable to refresh sync settings. Retrying…';
      if (!loadError) message(error, errorText(problem));
      loadError = true;
      updateControls();
    }
  }

  async function run(action: () => Promise<unknown>, populate = false): Promise<void> {
    if (busy) return;
    ++requestId;
    busy = true;
    updateControls();
    message(error, null);
    try {
      await action();
      refreshAssignments();
    } catch (problem) {
      message(error, errorText(problem));
      error.scrollIntoView({ block: 'center' });
    } finally {
      busy = false;
      updateControls();
      await load(populate);
    }
  }

  element('open-sync', HTMLButtonElement).addEventListener('click', () => {
    message(error, null);
    loadError = false;
    settings = null;
    updateControls();
    dialog.showModal();
    dialog.scrollTop = 0;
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
  addList.addEventListener('click', () => startPairing(''));
  hidePairing.addEventListener('click', () => {
    clearCredentials();
    pairList.focus();
  });
  pairList.addEventListener('input', () => {
    clearCredentials();
    updateControls();
  });
  config.addEventListener('submit', event => {
    event.preventDefault();
    clearCredentials();
    void run(() => api.configureSync(true, hostname.value.trim(), address.value.trim(), port.valueAsNumber), true);
  });
  pause.addEventListener('click', () => {
    const current = settings;
    clearCredentials();
    if (current) void run(() => api.configureSync(false, current.hostname, current.address, current.port), true);
  });
  pairForm.addEventListener('submit', event => {
    event.preventDefault();
    const name = pairList.value.trim();
    if (!settings?.listening || !name) return;
    const useShortcut = event.submitter === shortcut;
    void run(async () => {
      // A QR may have been redeemed since the last status poll.
      const current = await api.syncSettings();
      if (!current.listening) throw new Error('Enable the receiver before pairing.');
      if (useShortcut && calendarBound(current, name)) throw new Error(shortcutNote.innerText);
      const replacing = current.sources.some(source => source.name === name);
      const reconnecting = !replacing && current.last.some(item => item.listName === name);
      if (replacing || reconnecting) {
        const effect = useShortcut
          ? 'Creating a Shortcut token immediately invalidates the previous connection.'
          : 'Redeeming the new QR invalidates the previous connection. If setup is interrupted, generate a fresh QR.';
        if (!await confirmChange(replacing ? `Replace pairing for “${name}”?` : `Reconnect “${name}”?`,
          `${replacing ? effect + ' ' : ''}Choose the same Apple list to keep its Windows history and pending edits. Use a distinct name for a different list.`,
          useShortcut ? 'Create token' : 'Generate QR')) return;
      }
      clearCredentials();
      if (!useShortcut) {
        const payload = JSON.stringify(await api.issueCompanionPairing(name));
        qrContainer.innerHTML = await renderQRCodeSVG(payload);
        pairingData.value = payload;
        element('pair-qr-name', HTMLHeadingElement).textContent = name;
        companion.hidden = false;
        hidePairing.hidden = false;
        qrContainer.focus();
        qrContainer.scrollIntoView({ block: 'center' });
        expiry = window.setTimeout(clearCredentials, 5 * 60_000);
        return;
      }
      const paired = await api.pairSource(name);
      const base = `https://${current.hostname}:${current.port}`;
      credentialsName.textContent = paired.name;
      token.value = paired.token;
      ticketUrl.value = `${base}/v1/sync-ticket`;
      syncUrl.value = `${base}/v1/sync-text`;
      credentials.hidden = false;
      hidePairing.hidden = false;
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
