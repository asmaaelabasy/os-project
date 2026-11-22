mod collector;
mod process;
mod ui;

fn main() {
    match collector::load() {
        Ok(snapshot) => ui::print_table(&snapshot),
        Err(e) => eprintln!("Cannot read /proc: {e}"),
    }
}