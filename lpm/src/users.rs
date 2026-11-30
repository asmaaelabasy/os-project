// Turns user numbers (UIDs) into names, using /etc/passwd.
// The file is read ONCE at start-up and kept in memory (a cache),
// because it almost never changes while the LPM runs.
use std::collections::HashMap;
use std::fs;

pub struct Users {
    names: HashMap<u32, String>, // e.g. 0 → "root", 1000 → "osasmaa"
}

impl Users {
    /// Reads /etc/passwd once. If it can't be read, the table is empty
    /// and numbers are shown instead of names.
    pub fn load() -> Users {
        let text = fs::read_to_string("/etc/passwd").unwrap_or_default();
        Users {
            names: parse_passwd(&text),
        }
    }

    /// The user's name, or the number itself if unknown (like ps does).
    pub fn name(&self, uid: u32) -> String {
        match self.names.get(&uid) {
            Some(name) => name.clone(),
            None => uid.to_string(),
        }
    }
}

// Pure parsing. Each line: name:password:uid:gid:info:home:shell
fn parse_passwd(text: &str) -> HashMap<u32, String> {
    let mut names = HashMap::new();
    for line in text.lines() {
        let mut parts = line.split(':');
        let (Some(name), Some(_password), Some(uid)) = (parts.next(), parts.next(), parts.next())
        else {
            continue; // not a valid line: skip it
        };
        if let Ok(uid) = uid.parse::<u32>() {
            names.insert(uid, name.to_string());
        }
    }
    names
}

#[cfg(test)]
mod tests;
