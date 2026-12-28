//! Bounded breadth-first file search ported from `backend/src/services/files.js`.

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::time::Instant;

use serde_json::{json, Value};

fn skip_dirs() -> &'static HashSet<&'static str> {
    static SKIP: std::sync::OnceLock<HashSet<&'static str>> = std::sync::OnceLock::new();
    SKIP.get_or_init(|| {
        [
            "node_modules",
            ".git",
            ".svn",
            ".hg",
            "AppData",
            "Library",
            ".cache",
            ".local",
            ".npm",
            ".vscode",
            ".idea",
            "__pycache__",
            "venv",
            ".venv",
            "System Volume Information",
            "$Recycle.Bin",
            "Windows",
            "Program Files",
            "Program Files (x86)",
            "ProgramData",
            "proc",
            "sys",
            "dev",
            "run",
        ]
        .into_iter()
        .collect()
    })
}

/// Roots used when the user did not configure search folders.
pub fn default_search_roots(configured: &[String]) -> Vec<PathBuf> {
    let from_settings: Vec<PathBuf> = configured
        .iter()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .collect();
    if !from_settings.is_empty() {
        return from_settings;
    }
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let mut roots: Vec<PathBuf> = Vec::new();
    for candidate in [home.join("Desktop"), home.join("Documents"), home.join("Downloads"), home.clone()] {
        if !roots.contains(&candidate) {
            roots.push(candidate);
        }
    }
    roots
}

fn existing_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut result = Vec::new();
    for root in roots {
        if root.is_dir() {
            let absolute = std::path::absolute(root).unwrap_or_else(|_| root.clone());
            if !result.contains(&absolute) {
                result.push(absolute);
            }
        }
    }
    result
}

fn mtime_iso(meta: &std::fs::Metadata) -> Option<String> {
    let modified = meta.modified().ok()?;
    let datetime: chrono::DateTime<chrono::Utc> = modified.into();
    Some(datetime.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

/// Search files below the default or configured roots.
/// Mirrors `searchFiles(query, { roots, limit, maxDepth, timeBudgetMs })`.
pub fn search_files(
    query: &str,
    roots: &[String],
    limit: usize,
    max_depth: usize,
    time_budget_ms: u64,
) -> Value {
    let mut raw = query.trim().to_string();
    if raw.starts_with('"') || raw.starts_with('\'') {
        raw.remove(0);
    }
    if raw.ends_with('"') || raw.ends_with('\'') {
        raw.pop();
    }
    let raw = raw.trim().to_string();
    if raw.is_empty() {
        return json!({ "query": raw, "results": [], "truncated": false, "searched": 0 });
    }
    let tokens: Vec<String> = raw
        .to_lowercase()
        .split_whitespace()
        .map(|t| t.to_string())
        .collect();
    let search_roots = existing_roots(&default_search_roots(roots));
    let started = Instant::now();
    let budget = std::time::Duration::from_millis(time_budget_ms.max(1));
    let mut queue: VecDeque<(PathBuf, usize)> = search_roots
        .iter()
        .map(|root| (root.clone(), 0usize))
        .collect();
    let mut visited: HashSet<PathBuf> = search_roots.iter().cloned().collect();
    let skip = skip_dirs();
    let mut results: Vec<(i64, String, Value)> = Vec::new();
    let mut searched: usize = 0;
    let mut truncated = false;
    let raw_lower = raw.to_lowercase();

    'outer: while let Some((dir, depth)) = queue.pop_front() {
        if started.elapsed() > budget || searched > 18_000 {
            truncated = true;
            break;
        }
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            if started.elapsed() > budget {
                truncated = true;
                break 'outer;
            }
            searched += 1;
            let name = entry.file_name().to_string_lossy().to_string();
            let full_path = dir.join(&name);
            let lower_name = name.to_lowercase();
            let file_type = entry.file_type().ok();
            let is_dir = file_type.as_ref().map(|t| t.is_dir()).unwrap_or(false);
            let is_symlink = file_type.as_ref().map(|t| t.is_symlink()).unwrap_or(false);
            if !skip.contains(name.as_str())
                && !visited.contains(&full_path)
                && tokens.iter().all(|token| lower_name.contains(token))
            {
                let mut size: u64 = 0;
                let mut modified: Option<String> = None;
                if let Ok(meta) = entry.metadata() {
                    size = meta.len();
                    modified = mtime_iso(&meta);
                }
                let exact = lower_name == raw_lower;
                let base_starts = tokens.first().map(|t| lower_name.starts_with(t)).unwrap_or(false);
                let score = (if exact { 100 } else { 0 }) + (if base_starts { 25 } else { 0 }) - (depth as i64) * 3;
                let folder = dir
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                results.push((
                    score,
                    name.clone(),
                    json!({
                        "name": name,
                        "path": full_path.to_string_lossy(),
                        "folder": folder,
                        "isDir": is_dir,
                        "size": size,
                        "modified": modified,
                        "score": score
                    }),
                ));
            }
            if is_dir
                && depth < max_depth
                && !skip.contains(name.as_str())
                && !name.starts_with('.')
                && !is_symlink
            {
                visited.insert(full_path.clone());
                queue.push_back((full_path, depth + 1));
            }
        }
    }

    results.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
            .then_with(|| a.1.cmp(&b.1))
    });
    let total_found = results.len();
    let cap = limit.clamp(1, 50);
    let items: Vec<Value> = results.into_iter().take(cap).map(|(_, _, value)| value).collect();
    let roots_out: Vec<String> = search_roots
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    json!({
        "query": raw,
        "results": items,
        "totalFound": total_found,
        "truncated": truncated,
        "searched": searched,
        "elapsedMs": started.elapsed().as_millis() as u64,
        "roots": roots_out
    })
}

/// Path helper used by tests and tools: convert a list of string roots to PathBufs.
pub fn roots_from(roots: &[String]) -> Vec<PathBuf> {
    roots.iter().map(PathBuf::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("jarvis-files-test-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn default_roots_use_configured_then_home_folders() {
        let configured = vec![" /tmp/a ".to_string(), "".to_string(), "/tmp/b".to_string()];
        let roots = default_search_roots(&configured);
        assert_eq!(roots, vec![PathBuf::from("/tmp/a"), PathBuf::from("/tmp/b")]);
        let fallback = default_search_roots(&[]);
        assert!(!fallback.is_empty());
        assert!(fallback.iter().any(|p| p.ends_with("Desktop")));
    }

    #[test]
    fn search_finds_nested_files_and_ranks_exact_name_first() {
        let dir = temp_dir("basic");
        std::fs::create_dir_all(dir.join("projects/notes")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules")).unwrap();
        std::fs::write(dir.join("projects/notes/report-2026.txt"), "hello").unwrap();
        std::fs::write(dir.join("projects/report.txt"), "larger file content").unwrap();
        std::fs::write(dir.join("projects/other.md"), "x").unwrap();
        std::fs::write(dir.join("node_modules/report.txt"), "skip").unwrap();

        let roots = vec![dir.to_string_lossy().to_string()];
        let result = search_files("report", &roots, 10, 5, 5000);
        assert_eq!(result["query"], "report");
        let results = result["results"].as_array().unwrap();
        assert_eq!(results.len(), 2, "{result}");
        // Both names start with the token: depth 1 gives 25 - 3 = 22, depth 2 gives 25 - 6 = 19.
        for item in results {
            assert_eq!(item["isDir"], false, "{item}");
            assert!(item["modified"].is_string(), "{item}");
        }
        let report_txt = results.iter().find(|r| r["name"] == "report.txt").unwrap();
        assert_eq!(report_txt["score"], 22);
        assert_eq!(report_txt["folder"], "projects");
        assert_eq!(report_txt["size"], "larger file content".len() as u64);
        let nested = results.iter().find(|r| r["name"] == "report-2026.txt").unwrap();
        assert_eq!(nested["score"], 19);
        assert_eq!(nested["folder"], "notes");

        // Asking for the exact filename ranks it first with the exact-match bonus.
        let exact = search_files("report.txt", &roots, 10, 5, 5000);
        let exact_results = exact["results"].as_array().unwrap();
        assert_eq!(exact_results[0]["name"], "report.txt");
        assert_eq!(exact_results[0]["score"], 122);

        let total = result["totalFound"].as_u64().unwrap();
        assert_eq!(total, 2);
        assert_eq!(result["truncated"], false);
        assert!(result["searched"].as_u64().unwrap() >= 4);
        assert_eq!(result["roots"].as_array().unwrap().len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_honors_limit_and_quotes_and_empty_query() {
        let dir = temp_dir("limits");
        for index in 0..5 {
            std::fs::write(dir.join(format!("note-{index}.txt")), "x").unwrap();
        }
        let roots = vec![dir.to_string_lossy().to_string()];
        let result = search_files("\"note\"", &roots, 2, 3, 5000);
        assert_eq!(result["query"], "note");
        assert_eq!(result["results"].as_array().unwrap().len(), 2);
        assert_eq!(result["totalFound"], 5);
        assert_eq!(result["truncated"], false);

        let empty = search_files("   ", &roots, 5, 3, 5000);
        assert_eq!(empty["results"].as_array().unwrap().len(), 0);
        assert_eq!(empty["searched"], 0);

        let missing = search_files("zzz-nothing", &roots, 5, 3, 5000);
        assert!(missing["results"].as_array().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn multiple_tokens_must_all_match() {
        let dir = temp_dir("tokens");
        std::fs::write(dir.join("alpha-beta.txt"), "x").unwrap();
        std::fs::write(dir.join("alpha.txt"), "x").unwrap();
        let roots = vec![dir.to_string_lossy().to_string()];
        let result = search_files("alpha beta", &roots, 10, 3, 5000);
        let results = result["results"].as_array().unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["name"], "alpha-beta.txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn roots_from_converts_strings() {
        let roots = roots_from(&["/tmp".to_string()]);
        assert_eq!(roots, vec![PathBuf::from("/tmp")]);
        assert!(Path::new("/tmp").is_dir());
    }
}
