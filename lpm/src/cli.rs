// Reads the command line once: how LPM should start.

pub const USAGE: &str = "\
LPM: a Linux process manager for the terminal.

Usage: lpm [OPTION]

  (no option)     Start screen: choose administrator or normal user
  --user          Normal user: act only on your own processes
  --admin         Administrator: asks for your password once
  --once          Print one table and exit
  -h, --help      Show this text
  -V, --version   Show the version";

/// What the command line asked for.
#[derive(Debug, PartialEq)]
pub enum Launch {
    Ask, // no option: show the start screen
    User,
    Admin,
    Once,
    Help,
    Version,
}

/// `args` = the options only (without the program name). Err = the message to print.
pub fn parse_args(args: &[String]) -> Result<Launch, String> {
    let (mut user, mut admin, mut once, mut help, mut version) = (false, false, false, false, false);
    for arg in args {
        match arg.as_str() {
            "--user" => user = true,
            "--admin" => admin = true,
            "--once" => once = true,
            "-h" | "--help" => help = true,
            "-V" | "--version" => version = true,
            other => return Err(format!("unknown option '{other}'")),
        }
    }
    Ok(if help {
        Launch::Help
    } else if version {
        Launch::Version
    } else if once {
        Launch::Once // prints only: rights don't matter
    } else if user && admin {
        return Err("--admin and --user can't be used together".to_string());
    } else if admin {
        Launch::Admin
    } else if user {
        Launch::User
    } else {
        Launch::Ask
    })
}

#[cfg(test)]
mod tests;
