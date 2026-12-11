use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PorcelainWorktree {
    pub path: String,
    pub head_sha: String,
    pub branch: String,
    pub is_bare: bool,
    pub is_detached: bool,
    pub is_locked: bool,
    pub lock_reason: Option<String>,
    pub is_prunable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatusEntry {
    pub path: String,
    pub orig_path: Option<String>,
    pub index_status: char,
    pub worktree_status: char,
    pub untracked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatusSummary {
    pub head_oid: Option<String>,
    pub branch: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub entries: Vec<GitStatusEntry>,
}

/// Parses `git worktree list --porcelain`.
pub fn parse_worktree_list_porcelain(output: &str) -> Vec<PorcelainWorktree> {
    let mut worktrees = Vec::new();
    let mut current: Option<PorcelainWorktree> = None;

    for raw_line in output.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() {
            if let Some(wt) = current.take() {
                worktrees.push(wt);
            }
            continue;
        }

        if let Some(path) = line.strip_prefix("worktree ") {
            if let Some(wt) = current.take() {
                worktrees.push(wt);
            }
            current = Some(PorcelainWorktree {
                path: path.to_string(),
                head_sha: String::new(),
                branch: String::new(),
                is_bare: false,
                is_detached: false,
                is_locked: false,
                lock_reason: None,
                is_prunable: false,
            });
        } else if let Some(wt) = current.as_mut() {
            if let Some(sha) = line.strip_prefix("HEAD ") {
                wt.head_sha = sha.to_string();
            } else if let Some(branch_ref) = line.strip_prefix("branch ") {
                wt.branch = branch_ref
                    .strip_prefix("refs/heads/")
                    .unwrap_or(branch_ref)
                    .to_string();
            } else if line == "bare" {
                wt.is_bare = true;
            } else if line == "detached" {
                wt.is_detached = true;
                if wt.branch.is_empty() {
                    wt.branch = "HEAD (detached)".to_string();
                }
            } else if line == "locked" {
                wt.is_locked = true;
            } else if let Some(reason) = line.strip_prefix("locked ") {
                wt.is_locked = true;
                wt.lock_reason = Some(reason.to_string());
            } else if line == "prunable" || line.starts_with("prunable ") {
                wt.is_prunable = true;
            }
        }
    }

    if let Some(wt) = current {
        worktrees.push(wt);
    }

    worktrees
}

/// Parses `git status --porcelain=v2 --branch`.
pub fn parse_status_porcelain_v2(output: &str) -> GitStatusSummary {
    let mut summary = GitStatusSummary {
        head_oid: None,
        branch: None,
        ahead: 0,
        behind: 0,
        entries: Vec::new(),
    };

    for raw_line in output.lines() {
        let line = raw_line.trim_end_matches('\r');
        if let Some(oid) = line.strip_prefix("# branch.oid ") {
            if oid != "(initial)" {
                summary.head_oid = Some(oid.to_string());
            }
        } else if let Some(head) = line.strip_prefix("# branch.head ") {
            summary.branch = Some(head.to_string());
        } else if let Some(ab) = line.strip_prefix("# branch.ab ") {
            let mut parts = ab.split_whitespace();
            if let Some(a) = parts.next().and_then(|s| s.strip_prefix('+')) {
                summary.ahead = a.parse().unwrap_or(0);
            }
            if let Some(b) = parts.next().and_then(|s| s.strip_prefix('-')) {
                summary.behind = b.parse().unwrap_or(0);
            }
        } else if let Some(rest) = line.strip_prefix("1 ") {
            // 1 <XY> <sub> <mH> <mI> <mW> <hH> <hI> <path>
            let parts: Vec<&str> = rest.splitn(8, ' ').collect();
            if parts.len() == 8 {
                let mut xy = parts[0].chars();
                let index_status = xy.next().unwrap_or('.');
                let worktree_status = xy.next().unwrap_or('.');
                summary.entries.push(GitStatusEntry {
                    path: parts[7].to_string(),
                    orig_path: None,
                    index_status,
                    worktree_status,
                    untracked: false,
                });
            }
        } else if let Some(rest) = line.strip_prefix("2 ") {
            // 2 <XY> <sub> <mH> <mI> <mW> <hH> <hI> <X><score> <path>\t<origPath>
            let parts: Vec<&str> = rest.splitn(9, ' ').collect();
            if parts.len() == 9 {
                let mut xy = parts[0].chars();
                let index_status = xy.next().unwrap_or('.');
                let worktree_status = xy.next().unwrap_or('.');
                let mut path_pair = parts[8].splitn(2, '\t');
                let path = path_pair.next().unwrap_or_default().to_string();
                let orig_path = path_pair.next().map(|s| s.to_string());
                summary.entries.push(GitStatusEntry {
                    path,
                    orig_path,
                    index_status,
                    worktree_status,
                    untracked: false,
                });
            }
        } else if let Some(path) = line.strip_prefix("? ") {
            summary.entries.push(GitStatusEntry {
                path: path.to_string(),
                orig_path: None,
                index_status: '?',
                worktree_status: '?',
                untracked: true,
            });
        }
    }

    summary
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_worktree_porcelain() {
        let sample = "\
worktree C:/repos/demo
HEAD a1b2c3d4e5f6
branch refs/heads/main

worktree C:/repos/demo-wt
HEAD f6e5d4c3b2a1
branch refs/heads/feat/effort-shifter
locked workspace-managed
";
        let list = parse_worktree_list_porcelain(sample);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].branch, "main");
        assert!(!list[0].is_locked);
        assert_eq!(list[1].branch, "feat/effort-shifter");
        assert!(list[1].is_locked);
        assert_eq!(list[1].lock_reason.as_deref(), Some("workspace-managed"));
    }

    #[test]
    fn parses_status_v2() {
        let sample = "\
# branch.oid 1234567890abcdef
# branch.head feat/test
# branch.ab +2 -1
1 .M N... 100644 100644 100644 abc def src/main.rs
? untracked.txt
";
        let status = parse_status_porcelain_v2(sample);
        assert_eq!(status.branch.as_deref(), Some("feat/test"));
        assert_eq!(status.ahead, 2);
        assert_eq!(status.behind, 1);
        assert_eq!(status.entries.len(), 2);
        assert_eq!(status.entries[0].path, "src/main.rs");
        assert_eq!(status.entries[0].worktree_status, 'M');
        assert!(status.entries[1].untracked);
    }
}
