# Schoolwork 3 Windows candidate review

Review this candidate against a synthetic list and a copy of your 2.4.2 store. Use the 2.4.2 app and its original data for everyday work until you approve the rehearsal.

If the earlier Phase 3 build is running, quit it from the Schoolwork tray icon before starting `Schoolwork-3-Windows-x64-Standalone.exe`.

## Rehearse migration

1. In the 2.4.2 tray menu, choose **Quit Schoolwork** before copying its assignment file. This gives you a stable copy of the last saved data.
2. From ordinary PowerShell in the folder containing the Phase 3 candidate, run the block below. Each run creates a separate rehearsal folder.

   ```powershell
   $reviewFolder = Join-Path (Get-Location).Path ('phase3-review-' + (Get-Date -Format yyyyMMdd-HHmmss))
   New-Item -ItemType Directory -Path $reviewFolder | Out-Null
   $original = Join-Path $env:LOCALAPPDATA 'app.schoolwork.desktop\assignments.json'
   $copy = Join-Path $reviewFolder 'v2-copy.json'
   Copy-Item -LiteralPath $original -Destination $copy -ErrorAction Stop
   $env:SCHOOLWORK_TEST_DATA_DIR = $reviewFolder
   $env:SCHOOLWORK_V2_DATA_FILE = $copy
   Start-Process '.\Schoolwork-3-Windows-x64-Standalone.exe'
   ```

3. In Schoolwork 3, open **iPhone Sync → Bring over Schoolwork 2.4.2 data → Review the upgrade** and select **Copy 2.4.2 data**. Do this before adding or syncing any tasks in this rehearsal. The new store is `assignments-v3.json` in the rehearsal folder.
4. Compare the lists with 2.4.2. Check title, class, date, optional time, completion, and reminder settings. To verify rollback, quit the candidate from its tray menu and reopen 2.4.2 using its usual launcher, outside the rehearsal PowerShell window. Keep the rehearsal folder if you need to inspect the migrated store later.

If the original assignment file is elsewhere, use its actual path as `$original`. To test solely with synthetic data, create the rehearsal folder and set `SCHOOLWORK_TEST_DATA_DIR`, then start the candidate and skip migration.

## Pair a synthetic list

1. In Schoolwork 3, open **iPhone Sync**. Replace the receiver fields with the PC’s reachable `.local` hostname and current private Wi‑Fi IPv4 address, then select **Enable sync**. Keep your iPhone on the same reachable local Wi‑Fi. Leave the standard port at `8443` if it is free. Stop any Phase 2 test receiver still using it.
2. Use the public certificate file shown in Settings to install the certificate on your iPhone. Under **Settings → General → About → Certificate Trust Settings**, enable full trust for the Schoolwork certificate. Keep the private key on Windows. [Apple’s certificate trust instructions](https://support.apple.com/en-us/102390)
3. Under **Paired Reminders lists**, enter the exact name of a synthetic list and select **Pair list**. Copy the listed token and both URLs. Leave your Phase 2 Shortcut available and duplicate it for this review.
4. In the copied Shortcut, keep the list-only **Find Reminders** filter, count of the original results, and text export loop. Update the destination and token to the values shown in Schoolwork. See the delivery-ticket instructions for the two requests.
5. Run the Shortcut from your iPhone. Schoolwork should show the imported reminders and report the sync time and counts. When a legacy review appears, compare the proposed links in **iPhone Sync → Review legacy matches** before approving. Ambiguous matches require review.

### Replace the delivery ID with a Schoolwork ticket

1. Put a **Text** action at the top with the token shown by Schoolwork. Keep that action's output handy as a magic variable for both requests.
2. Before **Find Reminders**, add **Get Contents of URL**. Use the **Ticket URL** from Schoolwork, ending in `/v1/sync-ticket`. Choose **POST** and **JSON**. Add the Text fields `list_name` (the exact selected list name) and `pairing_token` (the token Text variable).
3. Immediately after that request, add **Get Dictionary Value**. Read `delivery_id` from the ticket response.
4. Keep the existing export actions. In the final **Get Contents of URL** action, use the **Sync URL** from Schoolwork, ending in `/v1/sync-text`. Choose **POST** and **JSON**. Keep the original `list_name`, `count`, and `export` fields. Set `pairing_token` to the same token Text variable and `delivery_id` to the dictionary value from step 3. Keep **Quick Look** on this final response.
5. Remove the earlier **Current Date** and **Format Date** actions if they only generated the old delivery ID. Run the Shortcut with the PC awake and Schoolwork running. To pair a second list, duplicate the Shortcut, choose that list in **Find Reminders**, and replace the list name and token in both requests.

A ticket is valid for 15 minutes. For a new attempt after a failure or expiration, run the Shortcut again from the start to get a fresh ticket.

## Review the behavior

| Check | Expected result |
| --- | --- |
| Repeat a successful sync | Existing reminders remain single copies. The status reports unchanged items. |
| Edit a reminder on the iPhone | Title, due date, or completion updates in Schoolwork. PC-only class and reminder settings remain editable. |
| Delete one synced reminder from a populated test list | The next complete sync removes that Windows copy. PC-created items and other paired lists remain. |
| Delete the Windows copy of a reminder still on the iPhone | The next fresh sync adds it back. |
| Close the main window and sync again | The tray process still receives and saves the update. |
| Quit Schoolwork from the tray, tap the Shortcut, and reopen Schoolwork | The app does not receive sync while it is quit. A fresh tap after reopening recovers. |
| Preserve ordinary desktop behavior | Check deadline order, scrolling at minimum window size, notifications the prior evening and due day, and overdue notification behavior at launch. |

This candidate rejects an empty iPhone list and keeps its existing copy on Windows. Use populated synthetic lists for the review and remove individual reminders from a list that still contains other items. A separate real-device check must establish how Shortcuts distinguishes empty, missing, and renamed lists before empty-list deletion can be enabled. Keep the rehearsal on a reachable private LAN.
