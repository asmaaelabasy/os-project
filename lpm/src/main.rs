mod actions;
mod app;
mod cli;
mod collector;
mod consequences;
mod process;
mod safety;
mod system;
mod tree;
mod ui;
mod users;

mod alerts;
mod groups;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;

use cli::Launch;

use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let launch = match cli::parse_args(&args) {
        Ok(launch) => launch,
        Err(msg) => {
            eprintln!("lpm: {msg}. Try 'lpm --help'.");
            std::process::exit(2); // 2 = wrong command line
        }
    };
    // `let _`: a closed pipe (lpm --help | head) is not an error worth reporting.
    match launch {
        Launch::Help => {
            let _ = writeln!(std::io::stdout(), "{}", cli::USAGE);
            return Ok(());
        }
        Launch::Version => {
            let _ = writeln!(std::io::stdout(), "lpm {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }

    let users = users::Users::load(); // read /etc/passwd once

    // Text mode: `lpm --once` prints one table and exits (scripts, benchmarks, screen readers).
    if launch == Launch::Once {
        return run_once(&users);
    }

    // Rights are decided HERE, once: as root for the whole session, or as a normal user.
    let mut notice = None;
    if actions::my_uid() != 0 && launch != Launch::User {
        match choose_rights(launch == Launch::Ask)? {
            Start::Quit => return Ok(()),
            Start::User(why) => notice = why,
            Start::Admin => notice = Some(relaunch_as_admin()), // returns only if that failed
        }
    }

    let mut app = app::App::new(users)?;
    app.message = notice;
    let mut terminal = open_terminal(); // take over the terminal
    let result = run(&mut terminal, &mut app);
    ratatui::restore(); // always give the terminal back
    result
}

/// Takes over the terminal. With no terminal (started by a script, a service, or with setsid),
/// says so in one line and exits with code 1, instead of crashing.
fn open_terminal() -> ratatui::DefaultTerminal {
    ratatui::try_init().unwrap_or_else(|e| {
        let _ = ratatui::try_restore(); // undo the part that may have worked (raw mode)
        eprintln!("lpm: needs a terminal ({e}). For a plain table, use 'lpm --once'.");
        std::process::exit(1);
    })
}

const FALLBACK: &str = "running as a normal user";
const MAX_TRIES: u32 = 3;

/// What the start screens decided.
enum Start {
    Quit,
    User(Option<String>), // the reason, if the user wanted administrator but didn't get it
    Admin,                // sudo has accepted the password: relaunch as root
}

// The start screen (if `ask`) and the password box, all inside LPM's own screen.
// The terminal is restored on EVERY way out, errors included.
fn choose_rights(ask: bool) -> std::io::Result<Start> {
    let mut terminal = open_terminal();
    let result = start_screens(&mut terminal, ask);
    ratatui::restore();
    result
}

fn start_screens(terminal: &mut ratatui::DefaultTerminal, ask: bool) -> std::io::Result<Start> {
    if ask {
        match start_screen_keys(terminal)? {
            None => return Ok(Start::Quit),
            Some(false) => return Ok(Start::User(None)),
            Some(true) => {}
        }
    }
    if sudo_ready() {
        return Ok(Start::Admin); // no password needed right now
    }
    password_box(terminal)
}

fn start_screen_keys(terminal: &mut ratatui::DefaultTerminal) -> std::io::Result<Option<bool>> {
    loop {
        terminal.draw(ui::draw_start)?;
        if let Event::Key(key) = event::read()? {
            if key.kind != KeyEventKind::Press {
                continue;
            }
            match key.code {
                KeyCode::Char('a') => return Ok(Some(true)),
                KeyCode::Char('u') | KeyCode::Enter => return Ok(Some(false)),
                KeyCode::Char('q') | KeyCode::Esc => return Ok(None),
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    return Ok(None);
                }
                _ => {}
            }
        }
    }
}

/// The password while it is typed. Dropping it overwrites the bytes with zeros,
/// so it doesn't stay in memory (also on errors and early returns).
struct Secret(String);

impl Drop for Secret {
    fn drop(&mut self) {
        // SAFETY: zero bytes are valid UTF-8, so the String stays valid.
        for byte in unsafe { self.0.as_mut_vec() } {
            // volatile: the compiler may not skip this write because the memory is freed next.
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
    }
}

// The password box. Typed characters are shown as dots; MAX_TRIES wrong passwords → normal user.
fn password_box(terminal: &mut ratatui::DefaultTerminal) -> std::io::Result<Start> {
    // Room for a long password up front, so typing never moves it (and leaves a copy behind).
    let mut password = Secret(String::with_capacity(256));
    let mut note: Option<String> = None;
    let mut tries_left = MAX_TRIES;
    loop {
        let typed = password.0.chars().count();
        terminal.draw(|frame| ui::draw_password(frame, typed, note.as_deref()))?;
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        let ctrl_c =
            key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => {
                return Ok(Start::User(Some(format!(
                    " ⚠ No password entered: {FALLBACK}"
                ))));
            }
            _ if ctrl_c => {
                return Ok(Start::User(Some(format!(
                    " ⚠ No password entered: {FALLBACK}"
                ))));
            }
            KeyCode::Char(c) if password.0.len() + c.len_utf8() <= password.0.capacity() => {
                password.0.push(c)
            }
            KeyCode::Backspace => {
                password.0.pop();
            }
            KeyCode::Enter if !password.0.is_empty() => {
                terminal.draw(|frame| ui::draw_password(frame, typed, Some("Checking…")))?;
                let accepted = sudo_accepts(&password.0);
                password = Secret(String::with_capacity(256)); // the old one is wiped here
                match accepted {
                    Ok(true) => return Ok(Start::Admin),
                    Ok(false) => {
                        tries_left -= 1;
                        if tries_left == 0 {
                            return Ok(Start::User(Some(format!(
                                " ⚠ Wrong password {MAX_TRIES} times: {FALLBACK}"
                            ))));
                        }
                        note = Some(ui::tries_left_text(tries_left));
                    }
                    Err(e) => {
                        return Ok(Start::User(Some(format!(
                            " ⚠ Could not start sudo ({e}): {FALLBACK}"
                        ))));
                    }
                }
            }
            _ => {}
        }
    }
}

// Does sudo work right now WITHOUT a password? (recently entered, or a NOPASSWD rule)
fn sudo_ready() -> bool {
    Command::new("sudo")
        .args(["-n", "true"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

// Gives the password to `sudo -S -v` through a pipe: never on the command line or in the
// environment, where other programs could read it in /proc/<pid>/cmdline or environ.
// -S = read the password from standard input; -p "" = no prompt; -v = only check and remember it.
// sudo's own messages are discarded so they can't draw over the screen.
// Ok(true) = accepted, Ok(false) = refused, Err = sudo could not be started.
fn sudo_accepts(password: &str) -> std::io::Result<bool> {
    let mut child = Command::new("sudo")
        .args(["-S", "-p", "", "-v"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut input) = child.stdin.take() {
        // A write error means sudo already ended; wait() below gives its answer.
        let _ = input.write_all(password.as_bytes());
        let _ = input.write_all(b"\n");
    } // `input` is closed here: if sudo asks again after a wrong password, it reads "end of input" and stops.
    Ok(child.wait()?.success())
}

// sudo has accepted the password: start LPM again as root with --admin (-n: never ask again).
// This copy waits for it and exits with the same status.
// Returns only when that didn't happen: the reason, shown in the status line.
fn relaunch_as_admin() -> String {
    let exe = match std::env::current_exe() {
        Ok(path) => path,
        Err(e) => return format!(" ⚠ Could not find LPM's program file ({e}): {FALLBACK}"),
    };
    let status = match Command::new("sudo")
        .arg("-n")
        .arg(&exe)
        .arg("--admin")
        .status()
    {
        Ok(status) => status,
        Err(e) => return format!(" ⚠ Could not start LPM as administrator ({e}): {FALLBACK}"),
    };
    let code = status.code().unwrap_or(1); // None = ended by a signal
    if code != 0 {
        eprintln!("LPM (administrator) ended with an error (code {code})");
    }
    std::process::exit(code);
}

// The interactive loop. Redraws only when something changed.
fn run(terminal: &mut ratatui::DefaultTerminal, app: &mut app::App) -> std::io::Result<()> {
    let mut needs_redraw = true;
    while app.running {
        if needs_redraw {
            terminal.draw(|frame| ui::draw(frame, app))?;
            needs_redraw = false;
        }
        if event::poll(Duration::from_millis(250))? {
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    if key.code == KeyCode::Char('c')
                        && key.modifiers.contains(KeyModifiers::CONTROL)
                    {
                        app.running = false; // Ctrl + C quits, like q
                    } else {
                        app.on_key(key.code);
                    }
                    needs_redraw = true;
                }
                Event::Resize(_, _) => needs_redraw = true,
                _ => {}
            }
        }

        if app.tick() {
            needs_redraw = true;
        }
        if app.last_refresh.elapsed() >= app::REFRESH_EVERY {
            app.refresh();
            needs_redraw = true;
        }
    }
    Ok(())
}

// Text mode: two readings one second apart, print once, exit.
fn run_once(users: &users::Users) -> std::io::Result<()> {
    let first = collector::load()?;
    std::thread::sleep(Duration::from_secs(1));
    let mut second = collector::load()?;
    collector::calculate_cpu(&first, &mut second);
    match ui::print_table(&mut std::io::stdout().lock(), &second, users) {
        // The reader stopped early (e.g. `lpm --once | head`): a normal end, not an error.
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        result => result,
    }
}
