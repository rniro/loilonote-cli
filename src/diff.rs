//! 2 つのノート（`.lnnote` / `.lnfragment` / API）のカード差分
//!
//! カードは `id` で対応付ける。`id` が無いカードは index で扱う。

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Added,
    Removed,
    Changed,
}

#[derive(Debug)]
pub struct FrameDiff {
    pub id: String,
    pub status: Status,
    pub old_index: Option<usize>,
    pub new_index: Option<usize>,
}

pub fn frames_of(body: &Value) -> Vec<Value> {
    body.pointer("/data/frames")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
}

fn key(f: &Value, index: usize) -> String {
    f.get("id")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .unwrap_or_else(|| format!("#{index}"))
}

/// `old` から `new` への差分（変更なしのカードは含めない）
pub fn diff_frames(old: &[Value], new: &[Value]) -> Vec<FrameDiff> {
    let new_by_id: std::collections::HashMap<String, usize> = new
        .iter()
        .enumerate()
        .map(|(i, f)| (key(f, i), i))
        .collect();
    let old_ids: std::collections::HashSet<String> =
        old.iter().enumerate().map(|(i, f)| key(f, i)).collect();

    let mut out = Vec::new();
    for (i, f) in old.iter().enumerate() {
        let id = key(f, i);
        match new_by_id.get(&id) {
            Some(&j) if new[j] == *f => {}
            Some(&j) => out.push(FrameDiff {
                id,
                status: Status::Changed,
                old_index: Some(i),
                new_index: Some(j),
            }),
            None => out.push(FrameDiff {
                id,
                status: Status::Removed,
                old_index: Some(i),
                new_index: None,
            }),
        }
    }
    for (j, f) in new.iter().enumerate() {
        let id = key(f, j);
        if !old_ids.contains(&id) {
            out.push(FrameDiff {
                id,
                status: Status::Added,
                old_index: None,
                new_index: Some(j),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_added_removed_changed() {
        let old = vec![
            json!({ "id": "a", "gadgets": { "title": { "text": "1" } } }),
            json!({ "id": "b" }),
            json!({ "id": "c" }),
        ];
        let new = vec![
            json!({ "id": "a", "gadgets": { "title": { "text": "2" } } }),
            json!({ "id": "c" }),
            json!({ "id": "d" }),
        ];
        let d = diff_frames(&old, &new);
        assert_eq!(d.len(), 3);
        assert_eq!((d[0].id.as_str(), d[0].status), ("a", Status::Changed));
        assert_eq!((d[0].old_index, d[0].new_index), (Some(0), Some(0)));
        assert_eq!((d[1].id.as_str(), d[1].status), ("b", Status::Removed));
        assert_eq!((d[2].id.as_str(), d[2].status), ("d", Status::Added));
        assert_eq!(d[2].new_index, Some(2));
    }

    #[test]
    fn identical_notes_have_no_diff() {
        let a = vec![json!({ "id": "x" }), json!({ "id": "y" })];
        assert!(diff_frames(&a, &a).is_empty());
    }

    #[test]
    fn frames_without_id_use_index() {
        let old = vec![json!({ "type": "title" })];
        let new = vec![json!({ "type": "title" }), json!({ "type": "pdf" })];
        let d = diff_frames(&old, &new);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].id, "#1");
        assert_eq!(d[0].status, Status::Added);
    }
}
