// Parent → children relationships (from PPIDs): used by the tree view and family warnings.
use std::collections::{HashMap, HashSet};

use crate::process::Process;

/// Guards against impossibly deep (or broken) chains: never recurse forever.
const MAX_DEPTH: usize = 64;

/// For each PID, the indexes (into `procs`) of its direct children, in PID order.
pub fn children_map(procs: &[Process]) -> HashMap<i32, Vec<usize>> {
    let mut map: HashMap<i32, Vec<usize>> = HashMap::new();
    for (i, p) in procs.iter().enumerate() {
        if p.ppid != p.pid {
            map.entry(p.ppid).or_default().push(i);
        }
    }
    for kids in map.values_mut() {
        kids.sort_by_key(|&i| procs[i].pid);
    }
    map
}

/// Everything under `pid` (children, grandchildren...) as (index, depth), depth 1 = child.
/// Tree order: each process is followed by its own descendants.
pub fn descendants(
    procs: &[Process],
    map: &HashMap<i32, Vec<usize>>,
    pid: i32,
) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    collect(procs, map, pid, 1, &mut out);
    out
}

fn collect(
    procs: &[Process],
    map: &HashMap<i32, Vec<usize>>,
    pid: i32,
    depth: usize,
    out: &mut Vec<(usize, usize)>,
) {
    if depth > MAX_DEPTH {
        return;
    }
    if let Some(kids) = map.get(&pid) {
        for &i in kids {
            out.push((i, depth));
            collect(procs, map, procs[i].pid, depth + 1, out);
        }
    }
}

/// Rows for the tree view: (index, prefix such as "│  ├─ ").
/// Keeps processes that match `keep`, plus their ancestors, so the tree stays connected.
pub fn tree_rows(procs: &[Process], keep: &dyn Fn(&Process) -> bool) -> Vec<(usize, String)> {
    let map = children_map(procs);
    let present: HashSet<i32> = procs.iter().map(|p| p.pid).collect();

    // Roots: processes whose parent isn't in the list (e.g. PID 1, whose parent is 0).
    let mut roots: Vec<usize> = (0..procs.len())
        .filter(|&i| !present.contains(&procs[i].ppid) || procs[i].ppid == procs[i].pid)
        .collect();
    roots.sort_by_key(|&i| procs[i].pid);

    let mut rows = Vec::new();
    for r in roots {
        if kept(procs, &map, r, keep, 0) {
            add_subtree(
                procs,
                &map,
                r,
                String::new(),
                String::new(),
                keep,
                0,
                &mut rows,
            );
        }
    }
    rows
}

// Is this process, or anything below it, worth showing?
fn kept(
    procs: &[Process],
    map: &HashMap<i32, Vec<usize>>,
    i: usize,
    keep: &dyn Fn(&Process) -> bool,
    depth: usize,
) -> bool {
    keep(&procs[i])
        || (depth < MAX_DEPTH
            && map
                .get(&procs[i].pid)
                .is_some_and(|kids| kids.iter().any(|&c| kept(procs, map, c, keep, depth + 1))))
}

// Adds a process with its prefix, then its kept children with their branch lines.
#[allow(clippy::too_many_arguments)]
fn add_subtree(
    procs: &[Process],
    map: &HashMap<i32, Vec<usize>>,
    i: usize,
    prefix: String,
    indent: String,
    keep: &dyn Fn(&Process) -> bool,
    depth: usize,
    rows: &mut Vec<(usize, String)>,
) {
    rows.push((i, prefix));
    if depth >= MAX_DEPTH {
        return;
    }
    let kids: Vec<usize> = map
        .get(&procs[i].pid)
        .map(|k| {
            k.iter()
                .copied()
                .filter(|&c| kept(procs, map, c, keep, depth + 1))
                .collect()
        })
        .unwrap_or_default();
    for (n, &c) in kids.iter().enumerate() {
        let last = n + 1 == kids.len();
        let branch = if last { "└─ " } else { "├─ " };
        let carry = if last { "   " } else { "│  " }; // what the grandchildren see on this column
        add_subtree(
            procs,
            map,
            c,
            format!("{indent}{branch}"),
            format!("{indent}{carry}"),
            keep,
            depth + 1,
            rows,
        );
    }
}

#[cfg(test)]
mod tests;
