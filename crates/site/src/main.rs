mod build;
mod seed;
mod serve;
mod store;

use std::{path::Path, process::ExitCode};

use journal::Result;

const USAGE: &str = "Usage:
  site check                Validate data/
  site build                Write the website to dist/
  site serve [PORT]         Run it here. Saves stay on this computer
  site seed FILE [--write]  Preview an import, or save it";

fn run(args: &[&str]) -> Result<()> {
    let root = Path::new(".");
    match args {
        ["check"] => {
            let data = store::load(root)?;
            println!(
                "OK: {} restaurants, {} visits",
                data.restaurants.len(),
                data.visits.len()
            );
            Ok(())
        }
        ["build"] => build::build(root, &store::load(root)?, false),
        ["serve"] => serve::serve(root, 4321),
        ["serve", port] => serve::serve(root, port.parse().map_err(|_| "Port must be a number")?),
        ["seed", file] => seed::run(root, Path::new(file), false),
        ["seed", file, "--write"] => seed::run(root, Path::new(file), true),
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
