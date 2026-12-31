#[path = "../linux/gui_worker.rs"]
mod gui_worker;
#[path = "../linux/mod.rs"]
mod linux;
#[path = "../linux/app.rs"]
mod linux_app;
#[path = "../widgets.rs"]
mod widgets;

fn main() -> eframe::Result {
    let args = std::env::args_os()
        .skip(1)
        .map(std::ffi::OsString::into_string)
        .collect::<Result<Vec<_>, _>>()
        .unwrap_or_else(|_| {
            eprintln!("Arguments must be valid Unicode");
            std::process::exit(1);
        });
    if args == ["--background"] {
        if let Err(err) = linux::saved_profiles::watch() {
            eprintln!("HorsePower background: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }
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
