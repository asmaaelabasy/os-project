mod collector;
mod process;
mod ui;
mod users;

use std::thread::sleep;
use std::time::Duration;

fn main() {
    let user_names = users::Users::load(); // read /etc/passwd once
    let mut previous = match collector::load() {
        Ok(snapshot) => snapshot,
        Err(e) => {
            eprintln!("Cannot read /proc: {e}");
            return;
        }
    };

    loop {
        sleep(Duration::from_secs(2));

        let mut current = match collector::load() {
            Ok(snapshot) => snapshot,
            Err(e) => {
                eprintln!("Cannot read /proc: {e}");
                return;
            }
        };

        collector::calculate_cpu(&previous, &mut current);
        print!("\x1B[2J\x1B[H"); // clear the screen and move the cursor to the top
        ui::print_table(&current, &user_names); // CHANGED: also pass the phone book

        previous = current; // this reading becomes the "before" for the next one
    }
}