// Unit tests for users.rs.
use super::*;

#[test]
fn passwd_lines_are_parsed() {
    let text = "root:x:0:0:root:/root:/bin/bash\nosasmaa:x:1000:1000:,,,:/home/osasmaa:/bin/bash\n";
    let names = parse_passwd(text);
    assert_eq!(names.get(&0).map(String::as_str), Some("root"));
    assert_eq!(names.get(&1000).map(String::as_str), Some("osasmaa"));
}

#[test]
fn bad_lines_are_skipped() {
    let names = parse_passwd("garbage\nalso:bad:notanumber:0\n");
    assert!(names.is_empty());
}

#[test]
fn unknown_uid_shows_the_number() {
    let users = Users {
        names: HashMap::new(),
    };
    assert_eq!(users.name(4242), "4242");
}
