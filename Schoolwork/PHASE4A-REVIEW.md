# Schoolwork 3.1 · Phase 4A review

Use the Windows x64 candidate with synthetic tasks or a copy of your Schoolwork 3.0 store. This lets you try the organizer and compare it with the existing app before moving everyday use to 3.1.

## Launch with separate data

Quit Schoolwork using its system tray menu before starting the candidate. Both versions use the same application identity, so opening the candidate while the other version is running brings the existing instance forward.

Run the following in PowerShell from the folder containing the candidate.

```powershell
$review = Join-Path (Get-Location).Path ('schoolwork-4a-review-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Path $review | Out-Null
$env:SCHOOLWORK_TEST_DATA_DIR = $review
Start-Process '.\Schoolwork-3.1-Windows-x64-Phase-4A.exe'
```

For a copied-data rehearsal, add a step between creating the directory and starting the candidate. With both versions stopped, copy your existing Schoolwork 3.0 `assignments-v3.json` to `$review`, keeping its filename. The usual Windows location is `%LOCALAPPDATA%\app.schoolwork.desktop.v3\assignments-v3.json`. Use only a copy. The first successful save upgrades the copy’s storage format, and the 3.0 executable uses the original version. The review profile can be discarded or kept as a record of the rehearsal.

## Review the organizer

1. Open **Organize lists**. Create a group and two PC lists, then put both lists in the group. Pin one, move a list up or down, and add a section.
2. Create a PC assignment in that section with a due date and alert preference. Add notes, tags, a flag, a priority, an HTTP or HTTPS link, and a subtask. Save, reopen the editor, and verify that the values and subtask completion are saved.
3. Search for the task using its notes or tags, filter by its list and section, then move it to the other PC list. Check that its due date and alert preference stay the same.
4. Quit and reopen the candidate with the same review directory. Verify the organization and task details persist. Check that deadline views and scrolling still work.
5. If rehearsing iPhone sync, pair a separate synthetic list in this review profile. After a successful import, pin or group the paired list and rerun the Shortcut. Its placement should stay the same and its iPhone-owned task fields should remain read-only on Windows.

The candidate retains the existing empty-list rejection. Follow [Empty-list investigation](PHASE4A-EMPTY-TEST.md) with a disposable iPhone list to check what Shortcuts reports in the empty, renamed, and deleted cases.

To return to everyday use after the test, quit the candidate from the tray and reopen your normal Schoolwork launcher outside the review PowerShell window.
