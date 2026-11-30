# Schoolwork · iPhone empty-list check

This check compares three cases on your iPhone: an existing empty Reminders list, a renamed list, and a deleted list. It uses one disposable list and a copy of your Shortcut. The Windows receiver can stay paused during the iPhone checks.

## Set up once

1. In Apple Reminders, create a regular list named **Schoolwork Empty Test**. Add one active reminder named **List probe**. Use a separate test list, not a list that contains your real work.
2. Duplicate your Schoolwork Shortcut and name the copy **Check Schoolwork List**. In the copy, remove both **Get Contents of URL** actions, the pairing-token action, and the action that reads the sync ticket. This copy runs entirely on the phone.
3. Open **Find Reminders**. Set its only filter to **List is Schoolwork Empty Test** and leave **Limit** off. Add or retain **Count**, choose **Items**, and set the input directly to the output of **Find Reminders**. Put **Quick Look** immediately after Count and set it to preview the Count output. This is the number to record. The original text loop is optional for this check. [Apple’s Find and Filter guide](https://support.apple.com/guide/shortcuts/apdbdab3433f/ios)
4. Run the test copy. It should show **1**. Keep this exact Find Reminders selection for the rest of the test. When the app presents an error or prompts you to pick a list, record what you see and close it without selecting a replacement. If you want the optional Windows confirmation, read its setup below before removing the reminder.

## Run the list changes in order

| Case | Change in Apple Reminders | What to record from the same Shortcut |
| --- | --- | --- |
| Existing empty list | Delete **List probe** while leaving **Schoolwork Empty Test** in place. Check that the list contains no active or completed reminders. | The Count result or the exact error if the action stops. |
| Renamed list with one reminder | Add a new **List probe**, then rename the list to **Schoolwork Renamed Test**. Leave the Shortcut’s original list filter untouched. | The Count result or error. If it finds the reminder, note whether the export shows the old or new list name. |
| Renamed empty list | Delete that disposable reminder, leaving **Schoolwork Renamed Test** in place. Keep the original filter. | The Count result or error. |
| Deleted list | Delete **Schoolwork Renamed Test** itself. Leave the original filter untouched, even if it now appears blank. | The Count result or error. If the run asks for a replacement list, record that as a prompt. |

Run each case before inspecting or changing the filter. If you inspect it afterward, note whether it shows the original name, the new name, or a blank selection. If the action picker on your iPhone offers a Reminders action that reads **lists directly**, record its exact name. A way to look up a list must work when the list has no reminders to help with this decision.

## Optional Windows confirmation with rehearsal data

If you also want to check Windows, pair **Schoolwork Empty Test** in the Phase 3 rehearsal store and sync it once while **List probe** is still present. Record the Windows count and last successful sync time. After the **Existing empty list** check, run the **paired** Shortcut once while the rehearsal receiver is enabled. The Phase 3 receiver rejects an empty snapshot with `empty_list_unverified` if it reaches the receiver. The Windows reminder and last successful sync time should remain the same. With the receiver paused, there is no import. The on-phone inspection Shortcut never changes the Windows store.

## What to send back

Share your iOS version, the four results, and the name of any list-reading action you found. A Count of **0** for both an empty and a deleted list means this Shortcut cannot tell those cases apart on its own. The actual iPhone result, including what happens after a rename, determines whether an empty snapshot can be recognized automatically. The receiver’s empty-list protection stays in place during the check.
