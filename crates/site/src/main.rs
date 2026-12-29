mod issues;
mod photo;
mod render;
mod seed;
mod store;

use std::{path::Path, process::ExitCode};

pub type Result<T> = std::result::Result<T, String>;

const USAGE: &str = "Usage:
  site check                                   Validate data/
  site build                                   Write the website to dist/
  site seed FILE [--write]                     Preview an import, or save it
  site apply-issues FILE OWNER [ISSUE_NUMBER]  Apply submissions, print JSON results";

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
        ["build"] => render::build(root, &store::load(root)?),
        ["seed", file] => seed::run(root, Path::new(file), false),
        ["seed", file, "--write"] => seed::run(root, Path::new(file), true),
        ["apply-issues", file, owner] => issues::run(root, Path::new(file), owner, None),
        ["apply-issues", file, owner, number] => {
            // Empty on manual runs, where no single issue started the workflow.
            let number = match *number {
                "" => None,
                n => Some(n.parse().map_err(|_| "Issue number must be a number")?),
            };
            issues::run(root, Path::new(file), owner, number)
        }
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
