// Unit tests for cli.rs (reading the command line).
use super::*;

fn parse(args: &[&str]) -> Result<Launch, String> {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    parse_args(&args)
}

#[test]
fn no_option_shows_the_start_screen() {
    assert_eq!(parse(&[]), Ok(Launch::Ask));
}

#[test]
fn each_option_is_recognised() {
    assert_eq!(parse(&["--user"]), Ok(Launch::User));
    assert_eq!(parse(&["--admin"]), Ok(Launch::Admin));
    assert_eq!(parse(&["--once"]), Ok(Launch::Once));
    assert_eq!(parse(&["-h"]), Ok(Launch::Help));
    assert_eq!(parse(&["--help"]), Ok(Launch::Help));
    assert_eq!(parse(&["-V"]), Ok(Launch::Version));
    assert_eq!(parse(&["--version"]), Ok(Launch::Version));
}

#[test]
fn unknown_option_is_an_error() {
    assert_eq!(parse(&["--admn"]), Err("unknown option '--admn'".to_string()));
    assert!(parse(&["--user", "extra"]).is_err());
}

#[test]
fn admin_and_user_together_is_an_error() {
    assert!(parse(&["--admin", "--user"]).is_err());
}

#[test]
fn help_wins_over_everything_else() {
    assert_eq!(parse(&["--admin", "--user", "--help"]), Ok(Launch::Help));
    assert_eq!(parse(&["--once", "--version"]), Ok(Launch::Version));
}
