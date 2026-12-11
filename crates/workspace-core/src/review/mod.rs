use crate::db::annotations::ReviewAnnotation;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HunkRange {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    pub lines: Vec<String>,
}

/// Parses unified diff hunks (`@@ -old_start,old_count +new_start,new_count @@`) for a single patch.
pub fn parse_unified_hunks(patch: &str) -> Vec<HunkRange> {
    let mut hunks = Vec::new();
    let mut current: Option<HunkRange> = None;

    for raw_line in patch.lines() {
        let line = raw_line.trim_end_matches('\r');
        if let Some(header) = line.strip_prefix("@@ ") {
            if let Some(h) = current.take() {
                hunks.push(h);
            }
            if let Some(range_part) = header.split(" @@").next() {
                let mut parts = range_part.split_whitespace();
                let old_spec = parts.next().unwrap_or("-1,0");
                let new_spec = parts.next().unwrap_or("+1,0");
                let (old_start, old_count) = parse_hunk_span(old_spec.trim_start_matches('-'));
                let (new_start, new_count) = parse_hunk_span(new_spec.trim_start_matches('+'));
                current = Some(HunkRange {
                    old_start,
                    old_count,
                    new_start,
                    new_count,
                    lines: Vec::new(),
                });
            }
        } else if let Some(h) = current.as_mut() {
            if line.starts_with('+') || line.starts_with('-') || line.starts_with(' ') {
                h.lines.push(line.to_string());
            }
        }
    }

    if let Some(h) = current {
        hunks.push(h);
    }

    hunks
}

fn parse_hunk_span(spec: &str) -> (u32, u32) {
    let mut it = spec.split(',');
    let start = it.next().and_then(|s| s.parse().ok()).unwrap_or(1);
    let count = it.next().and_then(|s| s.parse().ok()).unwrap_or(1);
    (start, count)
}

/// Defensively validates whether a saved annotation's line bounds still fall within
/// the current unified diff hunks before mounting it in the UI.
pub fn is_annotation_within_hunks(ann: &ReviewAnnotation, hunks: &[HunkRange]) -> bool {
    if hunks.is_empty() {
        return false;
    }
    for h in hunks {
        let (start, count) = if ann.side == "old" {
            (h.old_start, h.old_count)
        } else {
            (h.new_start, h.new_count)
        };
        if count == 0 {
            continue;
        }
        let end = start.saturating_add(count).saturating_sub(1);
        if ann.start_line >= start && ann.end_line <= end {
            return true;
        }
    }
    false
}

/// Extracts up to 3 lines of surrounding context around `(start_line..=end_line)` from parsed hunks.
pub fn extract_hunk_context(
    hunks: &[HunkRange],
    side: &str,
    start_line: u32,
    end_line: u32,
) -> String {
    let mut collected = Vec::new();

    for h in hunks {
        let mut old_ln = h.old_start;
        let mut new_ln = h.new_start;
        for line in &h.lines {
            let prefix = line.chars().next().unwrap_or(' ');
            let content = &line[prefix.len_utf8()..];
            let matches_side = match (side, prefix) {
                ("old", '-' | ' ') => Some(old_ln),
                ("new", '+' | ' ') => Some(new_ln),
                _ => None,
            };
            if let Some(ln) = matches_side {
                let min_ln = start_line.saturating_sub(3);
                let max_ln = end_line.saturating_add(3);
                if ln >= min_ln && ln <= max_ln {
                    collected.push(content.to_string());
                }
            }
            match prefix {
                '-' => old_ln += 1,
                '+' => new_ln += 1,
                _ => {
                    old_ln += 1;
                    new_ln += 1;
                }
            }
        }
    }

    collected.join("\n")
}

/// Compiles unresolved SQLite inline review annotations + 3 lines of surrounding hunk context
/// into the compact Markdown review prompt format from ARCHITECTURE Example 1.
pub fn compile_review_markdown(
    branch: &str,
    base_sha: &str,
    items: &[(&ReviewAnnotation, String)],
) -> String {
    let mut out = format!(
        "Please address these inline diff review comments on worktree `{branch}` (base `{base_sha}`):\n\n"
    );

    for (idx, (ann, context)) in items.iter().enumerate() {
        let range_label = if ann.start_line == ann.end_line {
            format!("{} line {}", ann.side, ann.start_line)
        } else {
            format!("{} lines {}–{}", ann.side, ann.start_line, ann.end_line)
        };
        let lang = infer_fence_lang(&ann.file_path);

        out.push_str(&format!(
            "{}. `{}` ({range_label}):\n   > {}\n",
            idx + 1,
            ann.file_path,
            ann.draft_text.trim().replace('\n', "\n   > ")
        ));
        if !context.trim().is_empty() {
            out.push_str(&format!("   ```{lang}\n"));
            for line in context.lines() {
                out.push_str(&format!("   {line}\n"));
            }
            out.push_str("   ```\n");
        }
        out.push('\n');
    }

    out
}

fn infer_fence_lang(file_path: &str) -> &'static str {
    let lower = file_path.to_ascii_lowercase();
    if lower.ends_with(".rs") {
        "rust"
    } else if lower.ends_with(".ts") || lower.ends_with(".tsx") {
        "ts"
    } else if lower.ends_with(".js") || lower.ends_with(".jsx") {
        "js"
    } else if lower.ends_with(".sql") {
        "sql"
    } else if lower.ends_with(".json") {
        "json"
    } else if lower.ends_with(".css") {
        "css"
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_bounds_and_compiles_compact_markdown() {
        let patch = "\
@@ -140,4 +140,6 @@
 pub async fn cancel_turn(&mut self, session_id: &str) -> Result<()> {
+    // missing pending permission cancellation
     self.send_notification(\"session/cancel\", json!({ \"sessionId\": session_id })).await
 }
";
        let hunks = parse_unified_hunks(patch);
        let ann = ReviewAnnotation {
            id: "a1".into(),
            worktree_id: "wt1".into(),
            file_path: "crates/workspace-core/src/acp/client.rs".into(),
            side: "new".into(),
            start_line: 141,
            end_line: 143,
            base_sha: "a1b2c3d".into(),
            draft_text: "Cancel all pending permissions before session/cancel.".into(),
            resolved: false,
            dispatched_session_id: None,
            created_at: String::new(),
            updated_at: String::new(),
        };

        assert!(is_annotation_within_hunks(&ann, &hunks));
        let ctx = extract_hunk_context(&hunks, &ann.side, ann.start_line, ann.end_line);
        let md = compile_review_markdown("feat/effort-shifter", "a1b2c3d", &[(&ann, ctx)]);
        assert!(md.contains("worktree `feat/effort-shifter` (base `a1b2c3d`)"));
        assert!(md.contains("crates/workspace-core/src/acp/client.rs"));
        assert!(md.contains("```rust"));
    }
}
