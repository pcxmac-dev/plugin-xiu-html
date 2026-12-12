use lhtml_wpt::{corpus, inventory, report};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn dispatch(args: &[String]) -> Result<(), String> {
    match args {
        [command, options @ ..] if command == "inventory" && (options.is_empty() || options == ["--selected"]) => {
            if let Some(root) = corpus::configured()? {
                inventory::write(&root, &report::output_dir(), !options.is_empty())
            } else {
                println!("inventory: not run (LHTML_WPT unset)");
                Ok(())
            }
        }
        [command, flag, path] if command == "report" && flag == "--expectations" => report::candidate(Path::new(path)),
        [command, files @ ..] if command == "report" && !files.is_empty() => {
            report::generate(&files.iter().map(PathBuf::from).collect::<Vec<_>>())
        }
        _ => Err(
            "usage: lhtml-wpt inventory [--selected] | report <results.tsv>... | report --expectations <results.tsv>"
                .into(),
        ),
    }
}

fn main() -> ExitCode {
    match dispatch(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
