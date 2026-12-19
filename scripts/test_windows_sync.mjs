// Exercises the release executable, its tray WebView and the HTTPS receiver
// with an isolated profile and generated credentials. No iPhone is contacted.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { access, mkdtemp, readFile, rm } from 'node:fs/promises';
import { createServer } from 'node:net';
import { request } from 'node:https';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

assert.equal(process.platform, 'win32', 'Run this check on Windows with WebView2 and Node 22 or later.');
const executable = fileURLToPath(
  new URL('../Schoolwork/src-tauri/target/release/schoolwork.exe', import.meta.url),
);
await access(executable);
const server = createServer();
await new Promise((ready, reject) => server.once('error', reject).listen(0, '127.0.0.1', ready));
const { port } = server.address();
await new Promise((resolve) => server.close(resolve));
const listenerProbe = createServer();
await new Promise((ready, reject) => listenerProbe.once('error', reject).listen(0, '127.0.0.1', ready));
const syncPort = listenerProbe.address().port;
await new Promise((resolve) => listenerProbe.close(resolve));
const folder = await mkdtemp(join(tmpdir(), 'schoolwork-loopback-'));
const child = spawn(executable, ['--background'], {
  windowsHide: true,
  stdio: 'ignore',
  env: {
    ...process.env,
    SCHOOLWORK_TEST_DATA_DIR: folder,
    WEBVIEW2_USER_DATA_FOLDER: join(folder, 'webview'),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=' + port,
  },
});

let socket;
try {
  let target;
  for (let attempt = 0; attempt < 80 && !target; ++attempt) {
    assert.equal(child.exitCode, null, 'Test app exited before its WebView was ready');
    try {
      const response = await fetch('http://127.0.0.1:' + port + '/json/list', {
        signal: AbortSignal.timeout(1000),
      });
      target = (await response.json()).find(
        (page) => page.type === 'page' && /\/$|\/index\.html$/.test(page.url),
      );
    } catch {}
    if (!target) await delay(250);
  }
  assert.ok(target, 'No native WebView page available');
  socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    socket.addEventListener('open', resolve, { once: true });
    socket.addEventListener('error', reject, { once: true });
  });
  let id = 0;
  function evaluate(
    expression,
    method = 'Runtime.evaluate',
    params = { expression, returnByValue: true, awaitPromise: true },
  ) {
    const next = ++id;
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(() => reject(new Error('WebView evaluation timed out')), 4000);
      const read = (event) => {
        const message = JSON.parse(event.data);
        if (message.id !== next) return;
        clearTimeout(timeout);
        socket.removeEventListener('message', read);
        if (message.error || message.result?.exceptionDetails) {
          reject(new Error(JSON.stringify(message.error ?? message.result.exceptionDetails)));
        } else {
          resolve(message.result?.result?.value);
        }
      };
      socket.addEventListener('message', read);
      socket.send(JSON.stringify({ id: next, method, params }));
    });
  }
  const invoke = (command, args = {}) =>
    evaluate(
      'window.__TAURI_INTERNALS__.invoke(' + JSON.stringify(command) + ',' + JSON.stringify(args) + ')',
    );
  const get = (id) => 'document.getElementById(' + JSON.stringify(id) + ')';
  const click = (id) => evaluate(get(id) + '.click()');
  async function until(check, max = 2000) {
    const end = Date.now() + max;
    do {
      if (await check()) return true;
      await delay(60);
    } while (Date.now() < end);
    return false;
  }
  assert.ok(
    await until(async () => {
      try {
        await invoke('snapshot');
        return true;
      } catch {
        return false;
      }
    }, 5000),
    'Store was not initialized',
  );
  assert.ok(await until(() => evaluate("document.getElementById('add')?.disabled===false"), 5000));
  const hostname = 'schoolwork-review.local';
  const config = await invoke('configure_sync', {
    enabled: true,
    hostname,
    address: '127.0.0.1',
    port: syncPort,
  });
  assert.ok(config.listening, config.message);
  const der = await readFile(config.certificatePath);
  const pem = '-----BEGIN CERTIFICATE-----\n' + der.toString('base64') + '\n-----END CERTIFICATE-----\n';
  function post(path, body) {
    return new Promise((ready, reject) => {
      const raw = JSON.stringify(body);
      const req = request(
        {
          host: '127.0.0.1',
          servername: hostname,
          ca: pem,
          port: syncPort,
          path,
          method: 'POST',
          headers: { 'content-type': 'application/json', 'content-length': Buffer.byteLength(raw) },
          timeout: 3000,
        },
        (response) => {
          let text = '';
          response.setEncoding('utf8');
          response.on('data', (chunk) => (text += chunk));
          response.on('end', () => ready({ status: response.statusCode, data: JSON.parse(text) }));
        },
      );
      req.on('error', reject);
      req.on('timeout', () => req.destroy(new Error('HTTPS timeout')));
      req.end(raw);
    });
  }

  const snapshot = () => invoke('snapshot');
  const settings = () => invoke('sync_settings');
  const pcRow = {
    title: 'Keep Windows',
    course: 'Maths',
    dueDate: null,
    dueTime: null,
    reminders: 'both',
  };
  const pc = (await invoke('save', { id: null, details: pcRow })).assignments.find(
    (t) => t.details.title === pcRow.title,
  );
  assert.ok(pc);
  const pair = async (name) => {
    const qr = await invoke('issue_companion_pairing', { name });
    const p = await post('/v1/pair', { list_name: name, code: qr.code });
    assert.equal(p.status, 200);
    assert.equal((await post('/v1/pair', { list_name: name, code: qr.code })).status, 409);
    const id = (await settings()).sources.find((row) => row.name === name).id;
    const auth = { list_name: name, pairing_token: p.data.pairing_token };
    return { name, id, auth, cal: 'calendar-' + id };
  };
  const [a, b, c] = [
    await pair('A Biology'),
    await pair('B Personal'),
    await pair('C ' + 'W'.repeat(94)),
  ];
  assert.equal((await settings()).sources.length, 3);
  const ticket = (source) => post('/v1/sync-ticket', source.auth);
  const note = 'Quote "Lab" \n---\ndue: not a deadline\nflag: Yes\n\n日本語';
  const reminder = (id, title, second, options = {}) => ({
    id,
    title,
    second,
    due: '20 Dec 2030 at 12:00 AM',
    ...options,
  });
  const row = (r, source) =>
    [
      '---',
      'id: ' + r.id,
      'title: ' + JSON.stringify(r.title),
      'list: ' + source.name,
      'due: ' + r.due,
      'completed: ' + (r.complete ? 'Yes' : 'No'),
      'created: 29/11/26, 7:15:' + r.second + ' AM GMT+9',
      'notes: ' + JSON.stringify(r.note || ''),
      'flag: No',
      'priority: None',
      'tags: ' + (r.midnight ? 'Schoolwork-midnight' : ''),
      'parent:',
      'subtask: ""',
      'recurring: ' + (r.repeat ? 'Yes' : 'No'),
    ].join('\n');
  const send = async (source, rows, twoWay = true, expected = 200, fields = {}) => {
    const tick = await ticket(source);
    assert.equal(tick.status, 200);
    const body = {
      ...source.auth,
      calendar_id: source.cal,
      two_way: twoWay,
      writeback: twoWay,
      count: rows.length,
      delivery_id: tick.data.delivery_id,
      export: ['Schoolwork export v2', ...rows.map((r) => row(r, source))].join('\n'),
      ...fields,
    };
    const out = await post('/v1/sync-text', body);
    assert.equal(out.status, expected, JSON.stringify([source.name, out.status, out.data.error]));
    return out.data;
  };
  const getItem = async (source, title) =>
    (await snapshot()).assignments.find(
      (t) => t.extra.listId === source.id && t.details.title === title,
    );
  const save = async (item, changed = {}, extra = {}) =>
    invoke('save', {
      id: item.id,
      details: { ...item.details, ...changed },
      extra: { ...item.extra, ...extra },
      context: {
        original: item.details,
        originalEarlyAlert: item.extra.earlyAlert ?? null,
        scope: 'thisAndFuture',
      },
    });
  const lab = reminder('lab', 'Move me', 23, { note, midnight: true });
  const ca = reminder('control-a', 'Same', 25),
    cb = reminder('control-b', 'Same', 25),
    cc = reminder('control-c', 'Same', 25);
  const series = reminder('repeat', 'Weekly review', 27, { repeat: true });
  const A = [ca, series];
  // The release starts in the tray. Test the first commit while hidden,
  // then a second commit in the open window before the five-second poll.
  await click('tile-all');
  assert.equal((await send(a, [...A, lab])).added, 3);
  await invoke('dismiss_reminders', { tokens: [], open: true });
  const activeCount = () => evaluate("document.getElementById('count-all').textContent");
  assert.ok(await until(async () => (await activeCount()) === '4'), 'Tray commit did not appear on open');
  assert.equal((await send(b, [cb], false)).added, 1);
  assert.ok(await until(async () => (await activeCount()) === '5'), 'Visible list did not refresh');
  console.log('PASS tray delivery, reopen, live All badge in the visible window.');
  assert.equal((await send(c, [cc])).added, 1);
  assert.equal((await send(a, [...A, lab])).unchanged, 3);
  assert.equal((await send(b, [cb], false)).unchanged, 1);
  assert.equal((await send(c, [cc])).unchanged, 1);
  assert.equal((await snapshot()).assignments.length, 6);
  assert.equal((await getItem(b, 'Same')).apple.editable, false);
  assert.equal((await getItem(a, 'Same')).apple.editable, true);
  assert.equal((await getItem(a, 'Weekly review')).apple.editable, false);
  const old = await getItem(a, lab.title);
  assert.equal(old.apple.notes, note);
  assert.equal(old.details.dueTime, '00:00:00');
  const early = { amount: 2, unit: 'hours' };
  await save(old, { course: 'Biology', reminders: 'dayBefore' }, { earlyAlert: early });
  assert.equal((await send(a, [...A, lab])).edits.length, 0);
  console.log(
    'PASS three QR codes, rejected replays, 3 isolated lists, repeat, recurring and one-way controls, Unicode notes and midnight.',
  );

  const status = async (source) => (await settings()).last.find((o) => o.sourceId === source.id);
  const checkpoint = (await status(b)).receipt.deliveryId;
  assert.equal((await send(b, [], false, 409)).error, 'empty_list_unverified');
  assert.equal((await status(b)).receipt.deliveryId, checkpoint);
  assert.equal((await send(b, [cb], false, 409, { calendar_id: 'wrong' })).error, 'calendar_mismatch');
  assert.equal((await status(b)).receipt.deliveryId, checkpoint);
  assert.equal((await send(c, [cc])).unchanged, 1);
  const checkPC = async (to, expectedCourse, when, alert) => {
    const dest = await getItem(to, lab.title);
    assert.ok(dest, 'Missing moved reminder');
    assert.equal(dest.details.course, expectedCourse, 'class on ' + to.name);
    assert.equal(dest.details.reminders, when);
    assert.deepEqual(dest.extra.earlyAlert ?? null, alert);
    assert.equal((await snapshot()).assignments.filter((t) => t.details.title === lab.title).length, 1);
    assert.equal(dest.apple.notes, note);
    return dest;
  };
  await send(a, A);
  await send(b, [cb, lab], false);
  const moved = await checkPC(b, 'Biology', 'dayBefore', early);
  assert.equal(moved.apple.editable, false);
  await save(moved, { course: '', reminders: 'none' }, { earlyAlert: null });
  await send(a, [...A, lab]);
  await send(b, [cb], false);
  const home = await checkPC(a, '', 'none', null);
  assert.ok(home.apple.editable);
  await save(home, { course: 'Maths', reminders: 'dueDay' }, { earlyAlert: early });
  await send(b, [cb, lab], false);
  await send(a, A);
  await checkPC(b, 'Maths', 'dueDay', early);
  assert.equal((await send(b, [cb, lab], false)).unchanged, 2);
  assert.ok(
    (await snapshot()).assignments.some((t) => t.id === pc.id && t.details.title === pcRow.title),
  );
  console.log(
    'PASS empty and mismatch isolation, both move orders, cleared preferences, early alerts, local task.',
  );

  const d = await pair('New fourth list');
  const hold = reminder('hold', 'Left behind', 40);
  await save(await getItem(c, 'Same'), { course: 'Statistics', reminders: 'none' });
  await send(c, [hold]);
  await send(d, [cc]);
  assert.equal((await getItem(d, 'Same')).details.course, 'Statistics');
  assert.equal((await getItem(d, 'Same')).details.reminders, 'none');
  const orig = await getItem(a, 'Same');
  await save(orig, { title: 'PC changed' });
  const first = await send(a, A);
  assert.equal(first.edits.length, 1);
  ca.title = 'PC changed';
  await send(a, A);
  assert.equal((await status(a)).pendingCount, 0, 'pending after interruption');
  await save(await getItem(a, ca.title), { title: 'PC second' });
  assert.equal((await send(a, A)).edits.length, 1);
  ca.title = 'Newer phone edit';
  const conflict = await send(a, A);
  assert.equal(conflict.conflicts, 1);
  assert.equal((await status(a)).conflictCount, 1);
  assert.equal((await send(c, [hold])).unchanged, 1);
  assert.equal((await status(c)).conflictCount, 0);
  console.log(
    'PASS first-ever destination delivery, simulated lost confirmation, per-list conflicting phone edit.',
  );
  const holdRow = await getItem(c, hold.title);
  await save(holdRow, { title: 'Pending on C', course: 'Art', reminders: 'none' });
  const replacement = reminder('stay', 'Stay on C', 42);
  await send(c, [replacement]);
  assert.equal((await status(c)).missingCount, 1);
  const resp = await send(d, [cc, hold]);
  assert.equal(resp.edits.length, 0);
  assert.equal((await getItem(d, hold.title)).details.course, 'Art');
  assert.equal((await status(d)).missingCount, 0);
  await click('open-sync');
  assert.ok(await until(() => evaluate("document.querySelectorAll('#sync-sources li').length===4")));
  for (let [width, height] of [
    [970, 680],
    [520, 470],
  ]) {
    await evaluate('', 'Emulation.setDeviceMetricsOverride', {
      width,
      height,
      deviceScaleFactor: 1,
      mobile: false,
    });
    await delay(100);
    let dims = await evaluate(
      "['html','#sync-dialog','#sync-sources','#sync-sources li'].map(s=>{const e=document.querySelector(s);return [s,e.clientWidth,e.scrollWidth]})",
    );
    assert.ok(
      dims.every(([_, w, full]) => w > 0 && full <= w + 1),
      JSON.stringify(dims),
    );
    const labels = await evaluate(
      "Array.from(document.querySelectorAll('#sync-sources li')).map(e=>e.textContent)",
    );
    assert.ok(labels.some((j) => j.includes('Two-way')) && labels.some((j) => j.includes('One-way')));
  }
  await click('revoke-' + a.id);
  assert.ok(await until(() => evaluate(get('sync-confirm') + '.open')));
  await click('sync-confirm-action');
  assert.ok(await until(async () => (await settings()).sources.length === 3));
  assert.equal((await ticket(a)).status, 401);
  assert.equal((await send(c, [replacement])).unchanged, 1);
  assert.ok((await snapshot()).assignments.some((t) => t.id === pc.id));
  assert.ok(await until(() => evaluate(get('sync-sources') + ".textContent.includes('Revoked')")));
  console.log(
    'PASS pending edit isolation on move, long-label status UI at 970x680 and 520x470, revocation and independent retry.',
  );

  const oldD = d;
  const newD = await pair(oldD.name);
  assert.equal(newD.id, oldD.id);
  assert.equal((await ticket(oldD)).status, 401);
  assert.equal((await status(newD)).twoWay, false, 'A replaced pairing must opt in again on Windows');
  assert.equal((await getItem(newD, 'Same')).apple.editable, false);
  assert.equal((await send(newD, [cc, hold], false)).unchanged, 2);
  assert.equal((await getItem(newD, 'Same')).details.course, 'Statistics');
  console.log(
    'PASS replacement invalidates only the previous token and resets consent before the next sync.',
  );

  await click('close-sync');
  await evaluate('', 'Emulation.clearDeviceMetricsOverride', {});
  await click('tile-all');
  // Reuse C as the origin because A was revoked in the preceding checks.
  const transfer = reminder('transfer', 'Transfer settings', 38);
  const custom = { amount: 37, unit: 'minutes' };
  const checkTransfer = (item, alert) => {
    assert.ok(item, 'Missing transferred reminder');
    assert.equal(item.details.course, 'Physics');
    assert.equal(item.details.reminders, 'none');
    assert.deepEqual(item.extra.earlyAlert ?? null, alert);
  };
  await send(c, [replacement, transfer]);
  await save(
    await getItem(c, transfer.title),
    { course: 'Physics', reminders: 'none' },
    { earlyAlert: custom },
  );
  await send(b, [cb, lab]);
  assert.equal((await getItem(b, cb.title)).apple.editable, true);
  await invoke('revoke_source', { id: b.id });
  const repaired = await pair(b.name);
  assert.equal(repaired.id, b.id);
  assert.equal((await ticket(b)).status, 401);
  assert.equal((await status(repaired)).twoWay, false);
  assert.equal((await getItem(repaired, cb.title)).apple.editable, false);
  // P6-01: departure must precede the first snapshot from the new pairing.
  await send(c, [replacement]);
  assert.equal(await getItem(c, transfer.title), undefined);
  const arrival = await send(repaired, [cb, lab, transfer], false);
  assert.equal(arrival.edits.length, 0);
  const transferred = await getItem(repaired, transfer.title);
  checkTransfer(transferred, custom);
  assert.equal(transferred.apple.editable, false);
  console.log('PASS departure before first re-paired snapshot preserves PC settings and resets consent.');

  // P6-02: reverse the move, opening the editable copy while both lists still contain it.
  const openTransfer = async (title) => {
    const selector = `button[aria-label="Edit ${title}"]`;
    const button = 'document.querySelector(' + JSON.stringify(selector) + ')';
    assert.ok(await until(() => evaluate(button + ' !== null')), 'No edit button for ' + title);
    await evaluate(button + '.click()');
    assert.ok(await evaluate(get('editor') + '.open'));
    assert.equal(await evaluate(get('title') + '.value'), title);
  };
  const submitTransfer = async () => {
    await click('save');
    assert.ok(await until(() => evaluate('!' + get('editor') + '.open')), 'Editor did not save');
  };
  await send(c, [replacement, transfer]);
  assert.ok(
    await until(() => evaluate(
      `Array.from(document.querySelectorAll('.task-title')).filter(
        el => el.textContent === ${JSON.stringify(transfer.title)}
      ).length === 2`,
    )),
    'Both copies must be visible before editing the destination',
  );
  await openTransfer(transfer.title);
  assert.equal(await evaluate(get('early-alert-toggle') + '.value'), 'none');
  await send(repaired, [cb, lab], false);
  checkTransfer(await getItem(c, transfer.title), custom);
  assert.ok(await evaluate(get('editor') + '.open'));
  assert.equal(await evaluate(get('early-alert-toggle') + '.value'), 'none');
  const renamed = 'Transfer renamed';
  await evaluate(get('title') + '.value = ' + JSON.stringify(renamed));
  await submitTransfer();
  checkTransfer(await getItem(c, renamed), custom);
  await openTransfer(renamed);
  assert.equal(await evaluate(get('early-alert-toggle') + '.value'), 'custom');
  await evaluate(`{
    const select = ${get('early-alert-toggle')};
    select.value = 'none';
    select.dispatchEvent(new Event('change', { bubbles: true }));
  }`);
  await submitTransfer();
  checkTransfer(await getItem(c, renamed), null);
  console.log('PASS title-only save in a stale editor preserves the transferred alert until explicitly cleared.');
  // Active conflict buttons and stale IPC calls must both respect revocation.
  const revoked = await getItem(a, 'PC second');
  const conflictId = revoked.apple.conflicts.title.id;
  await click('row-list-' + a.id);
  const locked = get('task-card-' + revoked.id);
  assert.ok(await until(() => evaluate(locked + "?.querySelector('.revoked') != null")));
  assert.equal(await evaluate(locked + ".querySelectorAll('.sync-review-action, .card-actions').length"), 0);
  await assert.rejects(invoke('resolve_sync_conflict', { id: revoked.id, conflictId, choice: 'usePhone' }), /revoked/);
  assert.equal((await getItem(a, 'PC second')).apple.conflicts.title.id, conflictId);
  console.log('PASS revoked conflict is visible read-only and stale decisions cannot consume pending work.');

  // A source-scoped approval survives an unrelated sync but not an edit to its own row.
  const audit = await pair('Review test');
  const anchor = reminder('audit-control', 'Control', 43);
  const originalRow = reminder('audit-originalRow', 'Original identity', 45);
  const linkedRow = { ...originalRow, id: 'audit-new' };
  await send(audit, [anchor, originalRow]);
  const requestLink = async () => {
    assert.equal((await send(audit, [anchor, linkedRow], true, 409)).error, 'link_review_required');
    const p = (await settings()).pending.find(e => e.sourceId === audit.id);
    assert.equal(p.matchesCount, 1);
    return { id: audit.id, deliveryId: p.deliveryId, revision: p.revision };
  };
  const beforeReview = await getItem(audit, originalRow.title);
  const stale = await requestLink();
  await save(beforeReview, { course: 'Art' });
  await assert.rejects(invoke('accept_sync_links', stale), /assignments changed/);
  const current = await requestLink();
  assert.equal((await send(newD, [cc, hold], false)).unchanged, 2);
  await invoke('accept_sync_links', current);
  assert.equal((await getItem(audit, originalRow.title)).id, beforeReview.id);
  assert.equal((await getItem(audit, originalRow.title)).details.course, 'Art');
  console.log('PASS approval survives another list delivery and rejects same-list changes.');

  await click('open-sync');
  const available = id => until(() => evaluate(get(id) + '?.disabled === false'));
  assert.ok(await available('pair-' + audit.id));
  await click('pair-' + audit.id);
  assert.ok(await evaluate(get('pair-shortcut') + '.disabled'));
  assert.ok(await evaluate('!' + get('pair-shortcut-note') + '.hidden'));
  assert.ok(await available('pair-source'));
  await click('close-sync');
  await assert.rejects(invoke('pair_source', { name: audit.name }), /pairing QR/);
  assert.equal((await send(audit, [anchor, linkedRow])).unchanged, 2);
  assert.equal((await status(audit)).twoWay, true);
  console.log('PASS a blocked Shortcut replacement leaves QR pairing and the active credential usable.');

  // Keep one unrelated row in this list and a different missing review in C.
  await invoke('set_submitted', { id: beforeReview.id, submitted: true });
  await send(audit, [anchor]);
  assert.equal((await status(audit)).missingCount, 1);
  await click('open-sync');
  assert.ok(await available('review-' + audit.id));
  await click('review-' + audit.id);
  assert.ok(await until(() => evaluate(get('assignment-scroll') + ' === document.activeElement')));
  assert.equal(await evaluate(get('view-count') + '.textContent'), '1');
  assert.equal(await evaluate(get('filter-details') + '.hidden'), true);
  const keep = get('task-card-' + beforeReview.id) + ".querySelector('.sync-review-action')";
  assert.equal(await evaluate(keep + '.textContent'), 'Keep PC-only copy');
  await evaluate(keep + '.focus()');
  await evaluate(keep + '.click()');
  assert.ok(await until(() => evaluate(get('empty-heading') + ".textContent === 'No reminders need review'")));
  assert.equal((await status(audit)).missingCount, 0);
  await click('tile-completed');
  assert.equal(await evaluate(get('filter-details') + '.hidden'), false);
  assert.ok(await evaluate(get('task-card-' + beforeReview.id) + ' !== null'));
  console.log('PASS list review reveals a completed missing item, retains a PC copy and restores normal filters.');

  const undatedIdentity = reminder('unknown-creation', 'No creation time', 46);
  const unknownExport = (source, items) => ({
    export: ['Schoolwork export v2', ...items.map(r => row(r, source))].join('\n')
      .replace('created: 29/11/26, 7:15:46 AM GMT+9', 'created: unknown'),
  });
  const rows = [anchor, undatedIdentity];
  await send(audit, rows, true, 200, unknownExport(audit, rows));
  const sourceRow = await getItem(audit, undatedIdentity.title);
  await save(sourceRow, { course: 'Physics' });
  await send(audit, rows, true, 200, unknownExport(audit, rows));
  assert.equal((await getItem(audit, undatedIdentity.title)).id, sourceRow.id);
  await send(audit, [anchor]);
  const destination = [cc, hold, undatedIdentity];
  await send(newD, destination, false, 200, unknownExport(newD, destination));
  assert.equal((await getItem(newD, undatedIdentity.title)).details.course, '');
  console.log('PASS absent creation times allow exact-ID updates and prevent speculative transfers.');
} finally {
  socket?.close();
  if (child.exitCode === null) {
    const exit = new Promise((resolve) => child.once('exit', resolve));
    child.kill();
    await Promise.race([exit, delay(2000)]);
  }
  if (child.exitCode !== null || child.signalCode !== null) {
    await rm(folder, { recursive: true, force: true, maxRetries: 6, retryDelay: 200 });
  }
}
