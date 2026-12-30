#[path = "../linux/mod.rs"]
mod linux;
#[path = "../linux/app.rs"]
mod linux_app;
#[path = "../widgets.rs"]
mod widgets;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        match linux::cli::run(&args) {
            Ok(()) => std::process::exit(0),
            Err(err) => {
                eprintln!("{err}");
                std::process::exit(1);
            }
        }
    }
    linux_app::run()
}
