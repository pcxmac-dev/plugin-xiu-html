//! `xiu-html`: looks at what plugin-xiu-html's engine makes of a local page. It reads files only,
//! inside one folder, and never the network; it starts nothing and listens on nothing.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use lhtml_cli::{
    CliError, Glyphs, display_list_json, dump_boxes, dump_diagnostics, dump_dom, dump_fragments, dump_styles,
    encode_png, engine, folder_images, load_page, rasterize,
};
use lhtml_display_list::{DisplayList, FontSource};
use lhtml_engine::Viewport;
use lhtml_text::{CosmicTextSystem, FixedTextSystem};

const USAGE: &str = "\
xiu-html: what plugin-xiu-html's engine makes of a local page (files only, never the network)

usage: xiu-html <command> [options] <file>

commands (the file is an HTML page unless said otherwise):
  dom             the DOM tree (the html5lib-tests format)
  styles          each element's computed values that differ from the initial ones
  boxes           the box tree
  fragments       the fragment tree (positions after layout)
  display-list    the display list as JSON (with --binary, its binary form to --output)
  diagnostics     encoding, quirks mode, what was not found or not supported
  render          the page rasterized to a PNG (--output)
  raster          a display list (.json, or the binary form) rasterized to a PNG (--output)

options:
  --width <px>      the viewport's width in CSS px (800)
  --height <px>     the viewport's height in CSS px (600)
  --scale <n>       device pixels per CSS px when rasterizing (1)
  --fixed-font      every glyph a 1em box, as WPT's Ahem font: results without the machine's fonts
  --root <folder>   the folder the page and what it names may be read from (the file's own folder)
  --binary          display-list: write the binary form
  -o, --output <f>  write here instead of to standard output
";

struct Args {
    command: String,
    file: PathBuf,
    width: f32,
    height: f32,
    scale: f32,
    fixed_font: bool,
    root: Option<PathBuf>,
    binary: bool,
    output: Option<PathBuf>,
}

fn parse_args() -> Result<Args, String> {
    let mut args = std::env::args().skip(1);
    let mut command = None;
    let mut file = None;
    let mut parsed = Args {
        command: String::new(),
        file: PathBuf::new(),
        width: 800.0,
        height: 600.0,
        scale: 1.0,
        fixed_font: false,
        root: None,
        binary: false,
        output: None,
    };
    let number = |name: &str, value: Option<String>| -> Result<f32, String> {
        let value = value.ok_or_else(|| format!("{name} needs a value"))?;
        match value.parse::<f32>() {
            Ok(v) if v.is_finite() && v > 0.0 => Ok(v),
            _ => Err(format!("{name}: {value} is not a number above 0")),
        }
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Err(String::new()),
            "--width" => parsed.width = number("--width", args.next())?,
            "--height" => parsed.height = number("--height", args.next())?,
            "--scale" => parsed.scale = number("--scale", args.next())?,
            "--fixed-font" => parsed.fixed_font = true,
            "--binary" => parsed.binary = true,
            "--root" => parsed.root = Some(args.next().ok_or("--root needs a folder")?.into()),
            "-o" | "--output" => parsed.output = Some(args.next().ok_or("--output needs a file")?.into()),
            other if other.starts_with('-') => return Err(format!("unknown option {other}")),
            other if command.is_none() => command = Some(other.to_string()),
            other if file.is_none() => file = Some(PathBuf::from(other)),
            other => return Err(format!("one file at a time ({other})")),
        }
    }
    parsed.command = command.ok_or("no command")?;
    parsed.file = file.ok_or("no file")?;
    Ok(parsed)
}

fn write_out(output: Option<&Path>, bytes: &[u8]) -> Result<(), CliError> {
    match output {
        Some(path) => std::fs::write(path, bytes).map_err(|e| CliError::Io(format!("{}: {e}", path.display()))),
        None => {
            use std::io::Write as _;
            std::io::stdout()
                .write_all(bytes)
                .map_err(|e| CliError::Io(e.to_string()))
        }
    }
}

/// Rasterizes a list, its images read inside `root`, and writes the PNG.
fn raster_to_png(
    list: &DisplayList,
    args: &Args,
    text: &mut dyn Glyphs,
    images: &mut dyn FnMut(&lhtml_display_list::ImageDescriptor) -> Option<lhtml_image::DecodedImage>,
) -> Result<(), CliError> {
    let output = args
        .output
        .as_deref()
        .ok_or_else(|| CliError::Io("render and raster need --output <file.png>".to_string()))?;
    // the list may come from a file: its image URLs go through the folder's resolver, as a
    // page's would (never another machine, never the network)
    let (image, notes) = rasterize(list, args.scale, text, images)?;
    for font in &notes.font_mismatches {
        eprintln!("note: {font} is drawn with another face than the list was made with");
    }
    for url in &notes.missing_images {
        eprintln!("note: {url} is not drawn (not found, or not a PNG)");
    }
    write_out(Some(output), &encode_png(&image)?)
}

fn folder_of(file: &Path) -> Result<PathBuf, CliError> {
    let file = file
        .canonicalize()
        .map_err(|e| CliError::Io(format!("{}: {e}", file.display())))?;
    file.parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| CliError::Io(format!("{}: no folder", file.display())))
}

fn run(args: &Args) -> Result<(), CliError> {
    let viewport = Viewport::new(args.width, args.height);
    if args.command == "raster" {
        let bytes = std::fs::read(&args.file).map_err(|e| CliError::Io(format!("{}: {e}", args.file.display())))?;
        let list = if bytes.starts_with(&lhtml_display_list::MAGIC) {
            DisplayList::from_bytes(&bytes)
        } else {
            DisplayList::from_json(&String::from_utf8_lossy(&bytes))
        }
        .map_err(CliError::Format)?;
        // a list made with the fixed face draws with it
        let fixed = args.fixed_font
            || (!list.fonts.is_empty()
                && list
                    .fonts
                    .iter()
                    .all(|f| f.source == FontSource::Builtin("fixed".into())));
        let mut text: Box<dyn Glyphs> = if fixed {
            Box::new(FixedTextSystem::new())
        } else {
            Box::new(CosmicTextSystem::with_system_fonts())
        };
        let root = match &args.root {
            Some(root) => root.clone(),
            None => folder_of(&args.file)?,
        };
        return raster_to_png(&list, args, &mut *text, &mut folder_images(&root)?);
    }
    let mut engine = engine(args.fixed_font);
    let session = load_page(&mut engine, &args.file, args.root.as_deref(), viewport)?;
    let output = args.output.as_deref();
    match args.command.as_str() {
        "dom" => write_out(output, dump_dom(&session).as_bytes()),
        "styles" => write_out(output, dump_styles(&session).as_bytes()),
        "boxes" => write_out(output, dump_boxes(&session).as_bytes()),
        "fragments" => write_out(output, dump_fragments(&session).as_bytes()),
        "diagnostics" => write_out(output, dump_diagnostics(&session).as_bytes()),
        "display-list" if args.binary => {
            let output = output.ok_or_else(|| CliError::Io("--binary needs --output <file>".to_string()))?;
            write_out(Some(output), &session.rendered().display_list.to_bytes())
        }
        "display-list" => write_out(output, display_list_json(&session).as_bytes()),
        "render" => {
            use lhtml_image::{BuiltinDecoder, ImageDecoder};
            let decoder = BuiltinDecoder::default();
            raster_to_png(
                &session.rendered().display_list,
                args,
                &mut **engine.text_mut(),
                &mut |image| decoder.decode(&session.image(&image.url)?.bytes).ok(),
            )
        }
        other => Err(CliError::Io(format!("unknown command {other}\n\n{USAGE}"))),
    }
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(why) => {
            if why.is_empty() {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            eprintln!("xiu-html: {why}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xiu-html: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lhtml_image::{BuiltinDecoder, ImageDecoder};

    fn golden(page: &str, expected: &[u8], width: f32, height: f32) {
        let output = std::env::temp_dir().join(format!(
            "lhtml-{}-{}.png",
            std::process::id(),
            Path::new(page).file_stem().unwrap().to_string_lossy()
        ));
        let args = Args {
            command: "render".into(),
            file: Path::new(env!("CARGO_MANIFEST_DIR")).join(page),
            fixed_font: true,
            scale: 1.,
            width,
            height,
            binary: false,
            root: None,
            output: Some(output.clone()),
        };
        run(&args).unwrap();
        let actual = std::fs::read(&output).unwrap();
        std::fs::remove_file(output).unwrap();
        let decoder = BuiltinDecoder::default();
        assert_eq!(decoder.decode(&actual).unwrap(), decoder.decode(expected).unwrap());
    }

    #[test]
    fn direct_render_matches_the_local_page() {
        golden(
            "fixtures/hello.html",
            include_bytes!("../fixtures/hello.png"),
            320.,
            240.,
        );
    }

    #[test]
    fn login_elements_match_the_demo() {
        golden(
            "../../examples/login.html",
            include_bytes!("../../../examples/login.png"),
            460.,
            300.,
        );
    }
}
