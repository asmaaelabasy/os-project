#[test]
fn effective_uid_is_the_second_number() {
    // passwd-like programs: real = 1000 (you), effective = 0 (acting as root)
    let status = "Name:\tpasswd\nUid:\t1000\t0\t0\t0\n";
    assert_eq!(effective_uid(status), Some(0));
}