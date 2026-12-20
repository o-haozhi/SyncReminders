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
    SCHOOLWORK_FIELD_REVIEW: '1',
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
      'priority: ' + (r.priority ?? 'None'),
      'tags: ' + (r.midnight ? 'Schoolwork-midnight' : ''),
      'parent:',
      'subtask: ""',
      'recurring: ' + (r.repeat ? 'Yes' : 'No'),
    ].join('\n');
  const send = async (source, rows, twoWay = true, expected = 200, fields = {}, replay = false) => {
    const tick = await ticket(source);
    assert.equal(tick.status, 200);
    if (fields.create_capable) assert.equal(tick.data.create_capable, true);
    if (fields.action_capable) assert.equal(tick.data.action_capable, true);
    if (fields.field_capable) assert.equal(tick.data.field_capable, true);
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
    if (replay) {
      const cached = await post('/v1/sync-text', body);
      assert.equal(cached.status, 200);
      assert.ok(!cached.data.action);
      assert.deepEqual(cached.data.creates ?? [], []);
      assert.deepEqual(cached.data.edits ?? [], []);
    }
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
  // Leave an independent PC change pending while the other row needs link approval.
  const controlBefore = await getItem(audit, anchor.title);
  const newTitle = 'Control revised';
  await save(controlBefore, { title: newTitle });
  const current = await requestLink();
  assert.equal((await send(newD, [cc, hold], false)).unchanged, 2);
  await invoke('accept_sync_links', current);
  assert.equal((await getItem(audit, originalRow.title)).id, beforeReview.id);
  assert.equal((await getItem(audit, originalRow.title)).details.course, 'Art');
  console.log('PASS approval survives another list delivery and rejects same-list changes.');

  // P6-11: undo the unsent PC edit. The phone later adopts the same new title.
  await save(await getItem(audit, newTitle), { title: anchor.title });
  assert.equal((await status(audit)).pendingCount, 0);
  anchor.title = newTitle;
  const afterUndo = await send(audit, [anchor, linkedRow]);
  assert.deepEqual(afterUndo.edits, []);
  assert.equal(afterUndo.conflicts, 0);
  assert.equal((await getItem(audit, newTitle)).id, controlBefore.id);
  console.log('PASS desktop link approval leaves an unrelated edit unsent and its undo preserves a later phone change.');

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

  const labList = await pair('Lab assignments');
  const pausedList = await pair('Field work');
  const labRows = [reminder('lab-anchor', 'Lab control', 47)];
  const fieldRows = [reminder('field-anchor', 'Field control', 48)];
  const capable = { create_capable: true };
  const byId = async id => (await snapshot()).assignments.find(t => t.id === id);
  const listRows = async source => (await snapshot()).assignments.filter(t => t.extra.listId === source.id);
  const waitForDom = async expression => assert.ok(await until(() => evaluate(expression), 6000), expression);
  const quick = async (source, title) => {
    const before = new Set((await listRows(source)).map(t => t.id));
    const listButton = 'row-list-' + source.id;
    await waitForDom(get(listButton) + ' != null');
    await click(listButton);
    await waitForDom(get('quick-add-notice') + '.textContent.includes(' + JSON.stringify(source.name) +
      ') && ' + get('quick-add-input') + '.getClientRects().length > 0');
    await evaluate(get('quick-add-input') + '.value = ' + JSON.stringify(title));
    await click('quick-add-btn');
    await waitForDom(get('quick-add-input') + ".value === '' && !" + get('quick-add-btn') + '.disabled');
    const added = (await listRows(source)).filter(t => !before.has(t.id));
    assert.equal(added.length, 1);
    assert.equal(added[0].details.title, title);
    assert.equal(added[0].creation.state, 'queued');
    return added[0];
  };
  await send(pausedList, fieldRows, true, 200, capable);
  const field = await quick(pausedList, 'Field notes');
  for (const enabled of [true, false]) {
    const legacy = await send(pausedList, fieldRows, enabled);
    assert.deepEqual(legacy.creates ?? [], []);
    assert.ok(!(await snapshot()).createListIds.includes(pausedList.id));
    assert.equal((await byId(field.id)).creation.paused, true);
  }
  await send(labList, labRows, true, 200, capable);
  const twins = [await quick(labList, 'Lab report'), await quick(labList, 'Lab report')];
  const ops = twins.map(t => t.creation.opId);
  assert.notEqual(ops[0], ops[1]);
  const dispatch = await send(labList, labRows, true, 200, capable, true);
  assert.equal(dispatch.creates.length, 2);
  for (const draft of twins) {
    const command = dispatch.creates.find(c => c.opId === draft.creation.opId);
    assert.equal(command.originId, draft.id);
    assert.equal(command.calendarId, labList.cal);
    assert.equal(command.title, draft.details.title);
    assert.equal(command.completed, false);
    assert.equal((await byId(draft.id)).creation.state, 'sent');
  }
  await waitForDom(get('creation-summary') + "?.textContent.includes('2 awaiting confirmation')");
  assert.equal((await byId(field.id)).creation.state, 'queued');
  console.log('PASS Quick Add dispatches distinct operations once while legacy and one-way sync pause another list.');

  // Simulate a lost final delivery. The next ticket carries the recorded IDs
  // in reverse snapshot order, with a phone edit already made to the first.
  labRows.push(reminder('result-b', 'Lab report', 49), reminder('result-a', 'Edited on phone', 49));
  const proof = { ...capable, create_results: { [ops[0]]: 'result-a', [ops[1]]: 'result-b' } };
  for (const fields of [proof, { ...proof, outcomes: {} }, capable]) {
    const result = await send(labList, labRows, true, 200, fields);
    assert.deepEqual(result.creates ?? [], []);
    if (fields.create_results) assert.deepEqual([...result.created].sort(), [...ops].sort());
    assert.equal((await listRows(labList)).length, 3);
    for (const [index, draft] of twins.entries()) {
      const linked = await byId(draft.id);
      assert.ok(linked.apple.editable && !linked.creation);
      assert.equal(linked.details.title, labRows[2 - index].title);
    }
  }
  console.log('PASS recorded IDs recover both drafts, preserve a later phone edit and survive repeated proof.');

  const uncertain = await quick(labList, 'Unverified');
  const retry = await quick(labList, 'Check first');
  assert.equal((await send(labList, labRows, true, 200, capable)).creates.length, 2);
  labRows.push(reminder('unverified', 'Unverified', 50));
  for (let attempt = 0; attempt < 2; attempt++) {
    const missing = await send(labList, labRows, true, 200, capable);
    assert.deepEqual(missing.creates ?? [], []);
    assert.equal(missing.create_reviews, 2);
    assert.equal((await byId(uncertain.id)).creation.state, 'review');
  }
  const matches = (await listRows(labList)).filter(t => t.details.title === 'Unverified');
  assert.equal(matches.length, 2);
  const candidate = matches.find(t => t.apple);
  const action = (draft, name) => get('task-card-' + draft.id) + "?.querySelector('.creation-" + name + "')";
  const select = action(uncertain, 'match');
  await waitForDom(select + ' != null');
  await evaluate('(() => { const menu = ' + select + '; menu.value = ' + JSON.stringify(candidate.id) +
    "; menu.dispatchEvent(new Event('change')); })()");
  await evaluate(action(uncertain, 'link') + '.click()');
  assert.ok(await until(async () => (await byId(uncertain.id))?.apple?.editable));
  assert.equal(await byId(candidate.id), undefined);
  await waitForDom(action(retry, 'retry') + ' != null');
  await evaluate(action(retry, 'retry') + '.click()');
  assert.ok(await evaluate(get('creation-dialog') + '.open'));
  assert.equal((await byId(retry.id)).creation.state, 'review');
  await click('creation-confirm');
  assert.ok(await until(async () => (await byId(retry.id)).creation?.state === 'queued'));
  const replacementOp = (await byId(retry.id)).creation.opId;
  assert.notEqual(replacementOp, retry.creation.opId);
  await assert.rejects(invoke('resolve_creation', {
    id: retry.id, opId: retry.creation.opId, choice: 'local', targetId: null,
  }), /changed/i);
  await waitForDom(action(retry, 'retry') + ' == null && ' + action(retry, 'local') + ' != null');
  await evaluate(action(retry, 'local') + '.click()');
  assert.ok(await until(async () => {
    const copy = await byId(retry.id);
    return copy && !copy.creation && !copy.apple;
  }));
  assert.deepEqual((await send(labList, labRows, true, 200, capable)).creates ?? [], []);
  assert.equal((await listRows(labList)).length, 4);
  console.log('PASS missing proof requires review, explicit linking or confirmed retry, and supports keeping a local copy.');

  // The full editor sends only shared fields. Deadline changes and local
  // settings survive the first acknowledgment and an unchanged repeat.
  await click('row-list-' + labList.id);
  await click('add');
  await waitForDom(get('editor') + '.open');
  assert.equal(await evaluate(get('task-list') + '.value'), labList.id);
  for (const [id, value] of Object.entries({
    title: 'Midnight creation', course: 'Physics', 'due-date': '2030-12-20',
    'due-time': '00:00', reminders: 'none', 'early-alert-toggle': '15-minutes',
  })) await evaluate(get(id) + '.value = ' + JSON.stringify(value));
  await click('save');
  await waitForDom('!' + get('editor') + '.open');
  const midnightDraft = await getItem(labList, 'Midnight creation');
  assert.equal(midnightDraft.creation.state, 'queued');
  await invoke('set_submitted', { id: midnightDraft.id, submitted: true });
  const outgoing = await send(labList, labRows, true, 200, capable);
  assert.deepEqual(outgoing.creates, [{
    opId: midnightDraft.creation.opId, originId: midnightDraft.id, calendarId: labList.cal,
    title: 'Midnight creation', dueDate: '2030-12-20', dueTime: '00:00:00', completed: true,
  }]);
  labRows.push(reminder('midnight-create', 'Midnight creation', 51, { complete: true, midnight: true }));
  const final = await send(labList, labRows, true, 200, {
    ...capable, outcomes: {}, create_results: { [midnightDraft.creation.opId]: 'midnight-create' },
  });
  assert.deepEqual(final.created, [midnightDraft.creation.opId]);
  await send(labList, labRows, true, 200, capable);
  const bound = await byId(midnightDraft.id);
  assert.equal(bound.status, 'submitted');
  assert.equal(bound.details.dueTime, '00:00:00');
  assert.equal(bound.details.course, 'Physics');
  assert.equal(bound.details.reminders, 'none');
  assert.deepEqual(bound.extra.earlyAlert, { amount: 15, unit: 'minutes' });
  assert.ok(!bound.creation && bound.apple);
  console.log('PASS paired full editor, explicit midnight, completion, class and local alert retention.');

  const fieldsList = await pair('Notes review');
  const fieldRow = reminder('field-item', 'Field review', 52, { note, priority: 'Low' });
  const weekly = reminder('field-weekly', 'Weekly notes', 53, { repeat: true });
  const reviewRows = [fieldRow, weekly];
  const exchange = (fields = {}) =>
    send(fieldsList, reviewRows, true, 200, { field_capable: true, ...fields });
  const selectList = async source => {
    const id = 'row-list-' + source.id;
    await waitForDom(get(id) + ' != null');
    await click(id);
  };
  const fieldLayout = async selectors => {
    for (const [width, height] of [[970, 680], [520, 470]]) {
      await evaluate('', 'Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
      await delay(80);
      const sizes = await evaluate(JSON.stringify(['html', '#assignment-scroll', ...selectors]) +
        '.map(s=>{const e=document.querySelector(s); return [s,e?.clientWidth,e?.scrollWidth]})');
      assert.ok(sizes.every(([, w, full]) => w > 0 && full <= w + 1), JSON.stringify({width, sizes}));
    }
    await evaluate('', 'Emulation.clearDeviceMetricsOverride', {});
  };
  const openFields = async (item, editable) => {
    const button = get('task-card-' + item.id) + "?.querySelector('.card-actions button[aria-label^=Edit]')";
    await waitForDom(button + ' != null');
    await evaluate(button + '.click()');
    await waitForDom(get('editor') + '.open');
    assert.equal(await evaluate(get('apple-fields') + '.hidden'), false);
    assert.equal(await evaluate(get('apple-notes') + '.readOnly'), !editable);
    assert.equal(await evaluate(get('apple-priority') + '.disabled'), !editable);
    if (!editable) await click('cancel');
  };
  await click('add');
  await waitForDom(get('editor') + '.open');
  assert.equal(await evaluate(get('apple-fields') + '.hidden'), true);
  await click('cancel');
  await send(fieldsList, reviewRows, false);
  await selectList(fieldsList);
  await openFields(await getItem(fieldsList, fieldRow.title), false);
  fieldRow.title = 'Legacy companion';
  await send(fieldsList, reviewRows);
  const legacy = await getItem(fieldsList, fieldRow.title);
  assert.equal(legacy.apple.fieldEditable ?? false, false);
  const card = get('task-card-' + legacy.id);
  const rendered = () => waitForDom(card + '?.textContent.includes(' + JSON.stringify(fieldRow.title) + ')');
  await rendered();
  await openFields(legacy, false);
  fieldRow.title = 'Field companion';
  await exchange();
  await rendered();
  await openFields(await getItem(fieldsList, weekly.title), false);
  console.log('PASS local editor hides Apple fields and one-way, legacy and recurring reminders lock them.');

  const currentReminder = () => byId(legacy.id);
  const editFields = async (notes, priority) => {
    const item = await currentReminder();
    assert.equal(item.apple.fieldEditable, true);
    await openFields(item, true);
    for (const [field, value] of Object.entries({ notes, priority })) {
      const control = get('apple-' + field);
      assert.equal(await evaluate(control + '.value'), item.apple[field]);
      await evaluate(control + '.value = ' + JSON.stringify(value));
      for (const event of ['input', 'change']) {
        await evaluate(control + ".dispatchEvent(new Event('" + event + "', { bubbles: true }))");
      }
    }
    await click('save');
    await waitForDom('!' + get('editor') + '.open');
    const saved = await currentReminder();
    assert.equal(saved.apple.notes, notes);
    assert.equal(saved.apple.priority, priority);
  };
  const command = async () => {
    const { edits } = await exchange();
    assert.equal(edits.length, 1);
    assert.equal(edits[0].externalId, fieldRow.id);
    assert.equal(edits[0].calendarId, fieldsList.cal);
    return edits[0];
  };
  const acknowledge = async pending => {
    const ids = Object.values(pending).map(field => field.opId);
    const ack = await exchange({ outcomes: Object.fromEntries(ids.map(id => [id, 'applied'])) });
    assert.deepEqual(ack.confirmed.slice().sort(), ids.sort());
    assert.equal((await status(fieldsList)).pendingCount, 0);
    assert.deepEqual((await exchange()).edits, []);
  };
  const spaced = '  📝 漢字\n---\n"quoted"\n  ';
  await editFields(spaced, 'high');
  fieldRow.title = 'Phone renamed';
  const requestFields = await command();
  assert.equal(requestFields.agreed.notes, note);
  assert.equal(requestFields.agreed.priority, 'low');
  assert.deepEqual(Object.keys(requestFields.pending).sort(), ['notes', 'priority']);
  assert.equal(requestFields.pending.notes.value, spaced);
  assert.equal(requestFields.pending.priority.value, 'high');
  assert.equal((await currentReminder()).details.title, fieldRow.title);
  fieldRow.note = spaced;
  fieldRow.priority = 'High';
  await acknowledge(requestFields.pending);
  await rendered();
  console.log('PASS editor preserves whitespace and Unicode across a phone rename, field commands and confirmation.');

  await editFields('', 'none');
  fieldRow.note = 'Competing phone note ' + 'W'.repeat(360);
  fieldRow.priority = 'Medium';
  assert.deepEqual((await exchange()).edits, []);
  await waitForDom(card + '?.querySelector(".sync-conflict[data-field]") != null');
  await fieldLayout(['#task-card-' + legacy.id, '.sync-conflict[data-field]', '.sync-conflict[data-field] button']);
  const choose = async (field, label) => {
    const selector = '.sync-conflict[data-field="' + field + '"] button[aria-label^="' + label + '"]';
    const button = card + '?.querySelector(' + JSON.stringify(selector) + ')';
    await waitForDom(button + ' != null');
    await evaluate(button + '.click()');
    await waitForDom(button + ' == null');
  };
  await choose('priority', 'Use iPhone');
  assert.equal((await currentReminder()).apple.priority, 'medium');
  assert.ok((await currentReminder()).apple.conflicts.notes);
  await choose('notes', 'Keep PC');
  const clear = await command();
  assert.deepEqual(Object.keys(clear.pending), ['notes']);
  assert.equal(clear.agreed.notes, fieldRow.note);
  assert.equal(clear.pending.notes.value, '');
  fieldRow.note = '';
  await acknowledge(clear.pending);
  assert.equal((await currentReminder()).apple.notes, '');
  console.log('PASS separate priority and notes conflicts honor Use iPhone and Keep PC, including a notes clear.');

  await editFields(spaced, 'none');
  fieldRow.title = 'Downgraded companion';
  const downgraded = await send(fieldsList, reviewRows);
  assert.deepEqual(downgraded.edits, []);
  assert.equal((await currentReminder()).apple.fieldEditable ?? false, false);
  await rendered();
  await openFields(await currentReminder(), false);
  await save(await currentReminder(), { title: 'Legacy title edit' });
  const mixed = await send(fieldsList, reviewRows);
  assert.equal(mixed.edits.length, 1);
  assert.deepEqual(Object.keys(mixed.edits[0].pending), ['title']);
  assert.equal(mixed.edits[0].agreed.notes, undefined);
  assert.equal(mixed.edits[0].agreed.priority, undefined);
  fieldRow.title = mixed.edits[0].pending.title.value;
  assert.equal(fieldRow.title, 'Legacy title edit');
  const restored = await command();
  assert.equal(restored.pending.notes.value, spaced);
  assert.equal(restored.pending.priority.value, 'none');
  fieldRow.note = spaced;
  fieldRow.priority = 'None';
  await acknowledge(restored.pending);
  console.log('PASS legacy delivery receives no field commands and pending changes resume on upgrade.');

  // A phone change after the Windows editor opened must survive an unrelated save.
  await rendered();
  await openFields(await currentReminder(), true);
  await fieldLayout(['#editor', '#apple-fields', '#apple-notes', '#apple-priority']);
  const localNote = 'PC edits only the note';
  await evaluate(get('apple-notes') + '.value = ' + JSON.stringify(localNote));
  fieldRow.priority = 'Low';
  await exchange();
  await click('save');
  await waitForDom('!' + get('editor') + '.open');
  const single = await command();
  assert.deepEqual(Object.keys(single.pending), ['notes']);
  assert.equal(single.pending.notes.value, localNote);
  assert.equal((await currentReminder()).apple.priority, 'low');
  fieldRow.note = localNote;
  await acknowledge(single.pending);
  console.log('PASS compact field controls, long conflicts and an independent phone priority edit during a PC notes save.');
  const originList = await pair('Action source');
  const targetList = await pair('Action destination');
  const recurringControl = reminder('action-week', 'Action weekly', 54, { repeat: true });
  const targetRows = [reminder('action-control', 'Destination control', 55)];
  const actionRows = [recurringControl, ...[56, 57, 58, 59].map(second =>
    reminder('action-' + second, 'Action item ' + second, second, { note }))];
  const upload = async (source = originList, rows = actionRows, results = {}, dispatching = false) => {
    const response = await send(source, rows, true, 200, {
      action_capable: true, field_capable: true,
      action_versions: Object.fromEntries(rows.map(r => [r.id, '1:2'])),
      action_results: results, ...(Object.keys(results).length ? { outcomes: {} } : {}),
    }, dispatching);
    if (!dispatching) assert.ok(!response.action);
    return response;
  };
  await upload(targetList, targetRows);
  await upload();
  const actionStart = await snapshot();
  for (const list of [originList, targetList]) assert.ok(actionStart.actionListIds.includes(list.id));
  const queueDelete = (id, revision) => invoke('queue_remote_action', {
    id, revision, kind: 'delete', destinationId: null, keepCopy: false,
  });
  const recurringItem = await getItem(originList, recurringControl.title);
  assert.ok(!recurringItem.actionEligible);
  await assert.rejects(queueDelete(recurringItem.id, actionStart.actionRevision), /Refresh/);
  const actionSettings = { course: 'Biology', reminders: 'dayBefore' };
  const checkSettings = item => {
    assert.equal(item.details.course, actionSettings.course);
    assert.equal(item.details.reminders, actionSettings.reminders);
    assert.deepEqual(item.extra.earlyAlert, early);
    assert.equal(item.apple ? item.apple.notes : item.extra.notes, note);
  };
  for (const r of actionRows.slice(1)) {
    const item = await getItem(originList, r.title);
    assert.equal(item.actionEligible, true);
    await save(item, actionSettings, { earlyAlert: early });
  }
  const firstAction = await getItem(originList, actionRows[1].title);
  await assert.rejects(queueDelete(firstAction.id, actionStart.actionRevision), /Refresh/);
  await upload();
  const remoteButton = async (id, name) => {
    const button = get('task-card-' + id) + "?.querySelector('.remote-" + name + "')";
    await waitForDom(button + ' != null');
    await evaluate(button + '.click()');
  };
  const queueAction = async (id, kind) => {
    await selectList(originList);
    await remoteButton(id, kind);
    await waitForDom(get('remote-dialog') + '.open');
    if (kind === 'move') {
      await evaluate(get('remote-destination') + '.value = ' + JSON.stringify(targetList.id));
      await evaluate(get('remote-destination') + ".dispatchEvent(new Event('change'))");
    } else await evaluate(get('remote-copy') + '.checked = true');
    await click('remote-confirm');
    await waitForDom('!' + get('remote-dialog') + '.open');
    const action = (await byId(id)).remoteAction;
    assert.equal(action.state, 'queued');
    assert.equal(action.kind, kind);
    assert.equal(action.keepCopy, kind === 'delete');
    return action.opId;
  };
  await queueAction(firstAction.id, 'delete');
  await remoteButton(firstAction.id, 'cancel');
  assert.ok(await until(async () => !(await byId(firstAction.id)).remoteAction));
  await upload();
  console.log('PASS ordinary sync, recurring rows, stale requests and cancelled deletes send no actions.');

  const issueAction = async (item, kind) => {
    const opId = await queueAction(item.id, kind);
    const { action } = await upload(originList, actionRows, {}, true);
    assert.equal(action.opId, opId);
    assert.equal(action.kind, kind);
    assert.equal(action.externalId, actionRows[1].id);
    assert.equal(action.calendarId, originList.cal);
    assert.equal(action.version, '1:2');
    assert.equal(action.destinationCalendarId ?? null, kind === 'move' ? targetList.cal : null);
    assert.equal((await byId(item.id)).remoteAction.state, 'sent');
    return opId;
  };
  const deletion = await issueAction(firstAction, 'delete');
  actionRows.splice(1, 1);
  await upload();
  assert.equal((await byId(firstAction.id)).remoteAction.state, 'review');
  const deletedProof = await upload(originList, actionRows, { [deletion]: 'deleted' });
  assert.deepEqual(deletedProof.action_confirmed, [deletion]);
  const retained = await byId(firstAction.id);
  assert.ok(!retained.apple && !retained.remoteAction);
  checkSettings(retained);
  console.log('PASS missing alone requires review and verified deletion retains notes and PC settings.');

  for (const destinationFirst of [true, false]) {
    const item = await getItem(originList, actionRows[1].title);
    const moveId = await issueAction(item, 'move');
    targetRows.push(...actionRows.splice(1, 1));
    const uniqueItem = async () => {
      const matches = (await snapshot()).assignments.filter(t => t.details.title === item.details.title);
      assert.deepEqual(matches.map(t => t.id), [item.id]);
      checkSettings(matches[0]);
      return matches[0];
    };
    if (destinationFirst) {
      await upload(targetList, targetRows);
      assert.equal((await uniqueItem()).extra.listId, originList.id);
    }
    const proof = await upload(originList, actionRows, { [moveId]: 'moved' });
    assert.deepEqual(proof.action_confirmed, [moveId]);
    assert.equal((await uniqueItem()).extra.listId, targetList.id);
    await upload(targetList, targetRows);
    await upload();
    const result = await uniqueItem();
    assert.equal(result.extra.listId, targetList.id);
    assert.ok(result.apple && !result.remoteAction);
  }
  console.log('PASS verified moves in both delivery orders retain one row, its identity and PC settings.');

  const ambiguous = await getItem(originList, actionRows[1].title);
  await issueAction(ambiguous, 'delete');
  actionRows[1].title += ' changed on phone';
  await upload();
  await upload();
  assert.equal((await byId(ambiguous.id)).remoteAction.state, 'review');
  await selectList(originList);
  await remoteButton(ambiguous.id, 'keep');
  assert.ok(await until(async () => !(await byId(ambiguous.id)).apple));
  await upload();
  checkSettings(await byId(ambiguous.id));
  assert.ok((await getItem(originList, actionRows[1].title)).apple);
  console.log('PASS changed phone reminder prevents reissue and allows separate local recovery.');

  const orphan = '11111111-1111-4111-8111-111111111111';
  const orphanResponse = await upload(originList, actionRows, { [orphan]: 'review' });
  assert.deepEqual(orphanResponse.action_unmatched, [orphan]);
  assert.deepEqual(orphanResponse.action_confirmed, []);
  const manual = await getItem(originList, actionRows[1].title);
  const sentId = await issueAction(manual, 'move');
  const refused = await send(originList, [], true, 409, {
    action_capable: true, field_capable: true, action_versions: {},
  });
  assert.equal(refused.error, 'empty_list_unverified');
  assert.equal((await byId(manual.id)).remoteAction.state, 'sent');
  await selectList(originList);
  await remoteButton(manual.id, 'review');
  await waitForDom(get('remote-dialog') + '.open');
  await fieldLayout(['#remote-dialog', '#remote-form', '#remote-confirm']);
  await click('remote-confirm');
  assert.ok(await until(async () => (await byId(manual.id)).remoteAction?.state === 'review'));
  await remoteButton(manual.id, 'keep');
  assert.ok(await until(async () => !(await byId(manual.id)).apple));
  const retired = await upload(originList, actionRows, { [sentId]: 'moved' });
  assert.deepEqual(retired.action_confirmed, [sentId]);
  assert.ok(!(await byId(manual.id)).apple);
  assert.ok((await getItem(originList, actionRows[1].title)).apple);
  console.log('PASS unmatched receipt, empty-source recovery, compact dialog and late proof after manual review.');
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
