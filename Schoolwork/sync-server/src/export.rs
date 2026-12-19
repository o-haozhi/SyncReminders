use chrono::{DateTime, FixedOffset, NaiveDate, NaiveTime, TimeZone, Utc};
use regex::Regex;
use schoolwork_core::SyncItem;
use std::sync::LazyLock;

const FIELDS: [&str; 13] = [
    "id", "title", "list", "due", "completed", "created", "notes", "flag", "priority", "tags", "parent",
    "subtask", "recurring",
];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
static CREATED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([0-9]{1,2})/([0-9]{1,2})/([0-9]{2}), ([0-9]{1,2}):([0-9]{2}):([0-9]{2}) (AM|PM) GMT([+-])([0-9]{1,2})(?::([0-9]{2}))?$")
        .expect("static date regex")
});
static DUE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([0-9]{1,2}) ([A-Za-z]{3}) ([0-9]{4}) at ([0-9]{1,2}):([0-9]{2}) (AM|PM)$")
        .expect("static due date regex")
});

fn clock_hour(text: &str, period: &str) -> Option<u32> {
    let hour: u32 = text.parse().ok()?;
    (1..=12).contains(&hour).then(|| hour % 12 + if period == "PM" { 12 } else { 0 })
}

fn created_at(text: &str) -> Option<DateTime<Utc>> {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let parts = CREATED.captures(&normalized)?;
    let minutes = parts.get(10).map_or(Some(0), |part| part.as_str().parse::<i32>().ok())?;
    if minutes > 59 {
        return None;
    }
    let offset = parts[9].parse::<i32>().ok()? * 3600 + minutes * 60;
    let zone = FixedOffset::east_opt(if &parts[8] == "+" { offset } else { -offset })?;
    let year = 2000 + parts[3].parse::<i32>().ok()?;
    zone.with_ymd_and_hms(
        year, parts[2].parse().ok()?, parts[1].parse().ok()?,
        clock_hour(&parts[4], &parts[7])?, parts[5].parse().ok()?, parts[6].parse().ok()?,
    ).single().map(|time| time.with_timezone(&Utc))
}

fn deadline(text: &str, tags: &[String]) -> Option<(Option<NaiveDate>, Option<NaiveTime>)> {
    if text.trim().is_empty() {
        return Some((None, None));
    }
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let parts = DUE.captures(&normalized)?;
    let month = MONTHS.iter().position(|month| *month == &parts[2])? as u32 + 1;
    let date = NaiveDate::from_ymd_opt(parts[3].parse().ok()?, month, parts[1].parse().ok()?)?;
    let time = NaiveTime::from_hms_opt(clock_hour(&parts[4], &parts[6])?, parts[5].parse().ok()?, 0)?;
    let midnight_tag = tags.iter().any(|tag| tag.eq_ignore_ascii_case("schoolwork-midnight"));
    Some((Some(date), (time != NaiveTime::MIN || midnight_tag).then_some(time)))
}

fn boolean(text: &str) -> Option<bool> {
    match text.trim() {
        "Yes" => Some(true),
        "No" => Some(false),
        _ => None,
    }
}

fn item(row: &[String], list_name: &str, quoted: bool) -> Result<SyncItem, &'static str> {
    if quoted && (row.len() != FIELDS.len() || row[0].trim().is_empty() || boolean(&row[12]).is_none()) {
        return Err("incomplete_row");
    }
    let (external_id, title, list, due, completed, creation, notes, flag, priority, tags, parent, subtask, recurring_val) = match row {
        [id, title, list, due, completed, creation, notes, flag, priority, tags, parent, subtask, rec] => {
            let ext = id.trim();
            (if ext.is_empty() { None } else { Some(ext.to_owned()) }, title, list, due, completed, creation, notes, flag, priority, tags, parent, subtask, boolean(rec).unwrap_or(false))
        }
        [id, title, list, due, completed, creation, notes, flag, priority, tags, parent, subtask] => {
            let ext = id.trim();
            (if ext.is_empty() { None } else { Some(ext.to_owned()) }, title, list, due, completed, creation, notes, flag, priority, tags, parent, subtask, false)
        }
        [title, list, due, completed, creation, notes, flag, priority, tags, parent, subtask] => {
            (None, title, list, due, completed, creation, notes, flag, priority, tags, parent, subtask, false)
        }
        _ => return Err("incomplete_row"),
    };
    if list.trim() != list_name || !parent.trim().is_empty() || title.trim().is_empty() {
        return Err("wrong_list_or_missing_title");
    }
    let priority = priority.trim().to_ascii_lowercase();
    if !matches!(priority.as_str(), "none" | "low" | "medium" | "high") {
        return Err("invalid_priority");
    }
    let tags: Vec<_> = tags.split([',', '\n']).map(str::trim).filter(|tag| !tag.is_empty())
        .map(str::to_owned).collect();
    let (due_date, due_time) = deadline(due, &tags).ok_or("invalid_due_date")?;
    Ok(SyncItem {
        external_id,
        created_at: if quoted && creation == "unknown" {
            // v2 requires a nonempty EventKit ID above.
            None
        } else {
            Some(created_at(creation).ok_or("invalid_creation_date")?)
        },
        title: title.trim().to_owned(),
        due_date,
        due_time,
        completed: boolean(completed).ok_or("invalid_completion")?,
        notes: if quoted { notes.clone() } else { notes.trim_end().to_owned() },
        flagged: boolean(flag).ok_or("invalid_flag")?,
        priority,
        tags,
        subtasks: subtask.lines().map(str::trim).filter(|name| !name.is_empty())
            .map(str::to_owned).collect(),
        recurring: recurring_val,
    })
}

pub fn parse(text: &str, list_name: &str, count: usize, field_capable: bool) -> Result<Vec<SyncItem>, &'static str> {
    let mut lines = text.lines();
    let quoted = match lines.next() {
        Some("Schoolwork export") => false,
        Some("Schoolwork export v2") => true,
        _ => return Err("missing_export_marker"),
    };
    if field_capable && !quoted {
        return Err("invalid_field_capability");
    }
    let mut items = Vec::new();
    let mut current: Option<Vec<String>> = None;
    for line in lines {
        if line.trim() == "---" {
            if let Some(row) = current.replace(Vec::with_capacity(FIELDS.len())) {
                items.push(item(&row, list_name, quoted)?);
            }
            continue;
        }
        let Some(row) = current.as_mut() else {
            if line.trim().is_empty() { continue; }
            return Err("missing_row_separator");
        };
        if let Some((key, value)) = line.trim_start().split_once(':') {
            // Older companions do not quote notes. Only the flag field can
            // terminate a notes block in that format.
            let legacy_note = !quoted && row.len() == 7 && key != "flag";
            if !legacy_note && FIELDS.contains(&key) {
                if row.is_empty() && key == "title" {
                    row.push(String::new()); // No ID provided, insert empty slot
                }
                if FIELDS.get(row.len()) != Some(&key) {
                    return Err("unexpected_export_field");
                }
                let value = value.strip_prefix(' ').unwrap_or(value);
                // Do not silently normalize an identifier used for writeback.
                if field_capable && key == "id" && !super::valid_identifier(value) {
                    return Err("invalid_snapshot");
                }
                if quoted && matches!(key, "title" | "notes" | "subtask") {
                    row.push(serde_json::from_str::<String>(value).map_err(|_| "invalid_quoted_field")?);
                } else {
                    row.push(value.to_owned());
                }
                continue;
            }
        }
        if !quoted && matches!(row.len().checked_sub(1).map(|index| FIELDS[index]), Some("notes" | "tags" | "subtask")) {
            let value = row.last_mut().expect("previous field checked");
            value.push('\n');
            value.push_str(line);
        } else if !line.trim().is_empty() {
            return Err("unexpected_export_line");
        }
    }
    if let Some(row) = current {
        items.push(item(&row, list_name, quoted)?);
    }
    if items.len() != count {
        return Err("row_count_mismatch");
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    fn parse(text: &str, list: &str, count: usize) -> Result<Vec<super::SyncItem>, &'static str> {
        super::parse(text, list, count, false)
    }
    use super::NaiveTime;

    const EXPORT: &str = "Schoolwork export\n---\n   title: Grocery\n   list: Test\n   due: 29 Nov 2026 at 12:00\u{202f}AM\n   completed: No\n   created: 28/11/26, 3:53:33\u{202f}PM GMT+9\n   notes: Test\nTwo lines\n   flag: Yes\n   priority: Low\n   tags: Schoolwork-midnight\n   parent:\n   subtask: Milk\nWater";

    #[test]
    fn reads_verified_shortcut_text_and_midnight() {
        let items = parse(EXPORT, "Test", 1).unwrap();
        let item = &items[0];
        assert_eq!(item.created_at.unwrap().to_rfc3339(), "2026-11-28T06:53:33+00:00");
        assert_eq!(item.due_time, Some(NaiveTime::MIN));
        assert_eq!(item.subtasks, ["Milk", "Water"]);
        assert_eq!(item.notes, "Test\nTwo lines");
        let date_only = EXPORT.replace("Schoolwork-midnight", "");
        assert!(parse(&date_only, "Test", 1).unwrap()[0].due_time.is_none());
    }


    #[test]
    fn only_identified_v2_rows_can_explicitly_omit_creation() {
        let text = "Schoolwork export v2\n---\nid: event\ntitle: \"A\"\nlist: Test\ndue:\ncompleted: No\ncreated: unknown\nnotes: \"\"\nflag: No\npriority: None\ntags:\nparent:\nsubtask: \"\"\nrecurring: No";
        assert_eq!(parse(text, "Test", 1).unwrap()[0].created_at, None);
        assert!(parse(&text.replace("id: event", "id:"), "Test", 1).is_err());
        for bad in ["", "malformed"] {
            assert_eq!(parse(&text.replace("unknown", bad), "Test", 1).unwrap_err(), "invalid_creation_date");
        }
        assert_eq!(parse(&text.replace("export v2", "export"), "Test", 1).unwrap_err(), "invalid_creation_date");
        let known = text.replace("unknown", "28/11/26, 3:53:33 PM GMT+9");
        assert_eq!(parse(&known, "Test", 1).unwrap()[0].created_at.unwrap().to_rfc3339(), "2026-11-28T06:53:33+00:00");
    }

    #[test]
    fn reads_export_with_id_and_recurring() {
        const EXPORT_WITH_ID: &str = "Schoolwork export\n---\n   id: ek-uuid-abc\n   title: Recurring chore\n   list: Test\n   due: 29 Nov 2026 at 5:00 PM\n   completed: Yes\n   created: 28/11/26, 3:53:33 PM GMT+9\n   notes: Clean room\n   flag: No\n   priority: None\n   tags: home\n   parent:\n   subtask: Dust\n   recurring: Yes";
        let items = parse(EXPORT_WITH_ID, "Test", 1).unwrap();
        let item = &items[0];
        assert_eq!(item.external_id.as_deref(), Some("ek-uuid-abc"));
        assert_eq!(item.title, "Recurring chore");
        assert!(item.completed);
        assert!(item.recurring);
        assert_eq!(item.subtasks, ["Dust"]);
    }

    #[test]
    fn legacy_note_can_include_field_labels_and_bad_quoted_rows_fail_closed() {
        let text = EXPORT.replace("Two lines", "due: see rubric\ntitle: heading");
        let item = parse(&text, "Test", 1).unwrap().remove(0);
        assert_eq!(item.notes, "Test\ndue: see rubric\ntitle: heading");
        let bad = text.replace("Schoolwork export", "Schoolwork export v2");
        assert_eq!(parse(&bad, "Test", 1).err(), Some("invalid_quoted_field"));
    }

    #[test]
    fn rejects_wrong_count_list_and_incomplete_export() {
        assert_eq!(parse(EXPORT, "Test", 2).err(), Some("row_count_mismatch"));
        assert_eq!(parse(EXPORT, "Other", 1).err(), Some("wrong_list_or_missing_title"));
        assert_eq!(parse("Schoolwork export\n---\ntitle: A", "Test", 1).err(), Some("incomplete_row"));
    }
}
