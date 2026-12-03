// Processes grouped by program name: "python3: 3 processes, 320 MB".
use std::collections::HashMap;

use crate::process::Process;

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub name: String,
    pub count: usize,
    pub cpu: f64,    // sum of the members' CPU %
    pub rss_kb: u64, // sum of the members' memory
}

/// One group per program name, busiest first (then largest memory, then name).
pub fn by_name(procs: &[Process]) -> Vec<Group> {
    let mut map: HashMap<&str, Group> = HashMap::new();
    for p in procs {
        let g = map.entry(p.name.as_str()).or_insert_with(|| Group {
            name: p.name.clone(),
            count: 0,
            cpu: 0.0,
            rss_kb: 0,
        });
        g.count += 1;
        g.cpu += p.cpu_percent;
        g.rss_kb += p.rss_kb;
    }
    let mut groups: Vec<Group> = map.into_values().collect();
    groups.sort_by(|a, b| {
        b.cpu
            .total_cmp(&a.cpu)
            .then(b.rss_kb.cmp(&a.rss_kb))
            .then(a.name.cmp(&b.name))
    });
    groups
}

#[cfg(test)]
mod tests;
