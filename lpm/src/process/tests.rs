// Unit tests for process.rs.
use super::*;

#[test]
fn every_state_letter_has_a_word() {
    for (letter, word) in [
        ('R', "running"),
        ('S', "sleeping"),
        ('D', "disk-wait"),
        ('T', "stopped"),
        ('t', "traced"),
        ('Z', "zombie"),
        ('X', "dead"),
        ('x', "dead"),
        ('I', "idle"),
        ('W', "other"),
    ] {
        assert_eq!(ProcState::from_letter(letter).word(), word, "{letter}");
    }
    assert_eq!(ProcState::from_letter('W'), ProcState::Other('W'));
}
