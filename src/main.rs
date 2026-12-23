//! mdi-convert: MDI to searchable PDF/A (spec 0001 §4). The argument parser, the order of a run
//! (§4.1), the words on stderr and the exit codes
//! (§4.3). The converting is `convert::convert`; the reading of the input and the writes that
//! never overwrite are the library's `input` and `output`.
//!
//! stderr is one line a fault, in this program's words, prefixed `mdi-convert: `; nothing is
//! printed on success. It never holds a byte of the input's text (spec 0001 §4.3, §7).

#![forbid(unsafe_code)]
#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic
)]

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use mdi_convert::convert::{Options, Outcome, convert};
use mdi_convert::date::Moment;
use mdi_convert::earlier;
use mdi_convert::font::search::{Dirs, Limits, Search};
use mdi_convert::input;
use mdi_convert::limits::MAX_INPUT_BYTES;
use mdi_convert::output::{self, PublishError, Whose};
use mdi_convert::refusal::Refusal;
use mdi_convert::render::{self, MAX_DPI, MAX_PAGE, RenderOptions, Rendered};

const USAGE: &str = "\
usage:
  mdi-convert [--report <report.json>] [--font-dir <dir>]... [--creator <text>] [--as-earlier <earlier.pdf>] <input.mdi> <output.pdf>
  mdi-convert render --page <n> --dpi <d> [--font-dir <dir>]... <input.mdi> <output.png>
  mdi-convert --help
  mdi-convert --version
  mdi-convert --describe
";

/// `--describe` (spec 0001 §4.4): fixed text, one JSON document, for a caller that runs converters
/// as plugins. The crate's version is the only part not written out here.
const DESCRIBE: &str = concat!(
    r#"{"contract":1,"tool":"mdi-convert","version":"#,
    '"',
    env!("CARGO_PKG_VERSION"),
    '"',
    r#","input":{"magic_hex":["45502a00"],"name":"MDI document","extensions":["mdi"]},"#,
    r#""output":{"extension":"pdf","name":"PDF"},"as_earlier":true,"checks":["#,
    r#"{"id":"C1","name":"Every drawing known","scope":"page","evidence":"report: pages[].unsupported, pages[].unkeyed, pages[].marks","fail":"page {page}: something on the page was left out or may be drawn wrongly"},"#,
    r#"{"id":"C2","name":"Text in = text out","scope":"page","evidence":"report: pages[].emf_text, pages[].marks.notes; renew: compared with the PDF's text (PDFKit)","fail":"page {page}: text differs from the original"},"#,
    r#"{"id":"C3","name":"MODI's own text","scope":"page","evidence":"report: pages[].modi_text; renew: every word found in the PDF's text (PDFKit)","fail":"page {page}: words MODI read are missing"},"#,
    r#"{"id":"C4","name":"Picture matches","scope":"page","evidence":"command: render; renew: compared with PDFKit's rendering","fail":"page {page}: the picture differs"},"#,
    r#"{"id":"C5","name":"Fonts installed","scope":"page","evidence":"report: pages[].fonts; renew: each font installed on the Mac","fail":"page {page}: a font was replaced"},"#,
    r#"{"id":"F1","name":"Page count","scope":"file","evidence":"report: output.units","fail":"the PDF has a different number of pages"},"#,
    r#"{"id":"F2","name":"PDF opens","scope":"file","evidence":"renew: the PDF opens in PDFKit","fail":"the PDF does not open"}]}"#,
    "\n"
);

fn version_line() -> String {
    format!("mdi-convert {}", env!("CARGO_PKG_VERSION"))
}

/// A conversion as asked for on the command line.
#[derive(Debug, PartialEq)]
struct Job {
    input: PathBuf,
    output: PathBuf,
    report: Option<PathBuf>,
    font_dirs: Vec<PathBuf>,
    creator: Option<String>,
    as_earlier: Option<PathBuf>,
}

/// What a command line asks for, before anything is done.
#[derive(Debug, PartialEq)]
enum Action {
    Version,
    Describe,
    Help,
    Convert(Job),
    Render(RenderJob),
}

/// A render as asked for on the command line (spec 0001 §4.2).
#[derive(Debug, PartialEq)]
struct RenderJob {
    input: PathBuf,
    output: PathBuf,
    page: u32,
    dpi: u32,
    font_dirs: Vec<PathBuf>,
}

/// A fault of the command line (exit 2): fixed words, never an argument echoed.
#[derive(Debug, PartialEq)]
struct Usage(&'static str);

/// Reads the arguments (without the program's name): options and the two positionals in any
/// order, `--` ends the options, an option takes the next argument whatever it starts with,
/// `--report`, `--creator` and `--as-earlier` at most once, `--font-dir` any number, `--opt=value` not
/// taken.
fn parse(args: &[OsString]) -> Result<Action, Usage> {
    if let [only] = args {
        if only == "--version" {
            return Ok(Action::Version);
        }
        if only == "--describe" {
            return Ok(Action::Describe);
        }
        if only == "--help" {
            return Ok(Action::Help);
        }
    }
    // `render` in first place is the subcommand; an input of that name is given after `--` (or as
    // `./render`).
    if let Some((first, rest)) = args.split_first()
        && first == "render"
    {
        return parse_render(rest);
    }
    let mut positional: Vec<PathBuf> = Vec::new();
    let mut report: Option<PathBuf> = None;
    let mut creator: Option<String> = None;
    let mut as_earlier: Option<PathBuf> = None;
    let mut font_dirs = Vec::new();
    let mut options_end = false;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let text = arg.to_str();
        if options_end || !text.is_some_and(|t| t.starts_with('-') && t.len() > 1) {
            // A name that is not UTF-8 cannot be an option, so it is a path.
            if !options_end && text.is_none() && arg.as_encoded_bytes().first() == Some(&b'-') {
                return Err(Usage("unknown option"));
            }
            positional.push(PathBuf::from(arg));
            continue;
        }
        match text {
            Some("--") => options_end = true,
            Some("--report") => {
                let value = rest.next().ok_or(Usage("--report needs a value"))?;
                if report.replace(PathBuf::from(value)).is_some() {
                    return Err(Usage("--report given twice"));
                }
            }
            Some("--font-dir") => {
                let value = rest.next().ok_or(Usage("--font-dir needs a value"))?;
                font_dirs.push(PathBuf::from(value));
            }
            Some("--creator") => {
                let value = rest.next().ok_or(Usage("--creator needs a value"))?;
                let value = value
                    .to_str()
                    .ok_or(Usage("--creator is not UTF-8"))?
                    .to_owned();
                if creator.replace(value).is_some() {
                    return Err(Usage("--creator given twice"));
                }
            }
            Some("--as-earlier") => {
                let value = rest.next().ok_or(Usage("--as-earlier needs a value"))?;
                if as_earlier.replace(PathBuf::from(value)).is_some() {
                    return Err(Usage("--as-earlier given twice"));
                }
            }
            _ => return Err(Usage("unknown option")),
        }
    }
    let mut paths = positional.into_iter();
    let (Some(input), Some(output), None) = (paths.next(), paths.next(), paths.next()) else {
        return Err(Usage("expected an input and an output"));
    };
    if report.as_ref() == Some(&output) {
        return Err(Usage("the report and the output are the same path"));
    }
    Ok(Action::Convert(Job {
        input,
        output,
        report,
        font_dirs,
        creator,
        as_earlier,
    }))
}

/// A decimal number of digits alone, from 1 to `max`.
fn number(value: &OsString, max: u32, why: &'static str) -> Result<u32, Usage> {
    let text = value.to_str().ok_or(Usage(why))?;
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Usage(why));
    }
    match text.parse::<u32>() {
        Ok(n) if (1..=max).contains(&n) => Ok(n),
        _ => Err(Usage(why)),
    }
}

/// The arguments of `render` (spec 0001 §4.2, §4.3), those after the word: `--page` and `--dpi`
/// once each, `--font-dir` any number, the two paths, `--` as in a conversion; `--report`,
/// `--creator` and `--as-earlier` are not taken.
fn parse_render(args: &[OsString]) -> Result<Action, Usage> {
    let mut positional: Vec<PathBuf> = Vec::new();
    let mut page: Option<u32> = None;
    let mut dpi: Option<u32> = None;
    let mut font_dirs = Vec::new();
    let mut options_end = false;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let text = arg.to_str();
        if options_end || !text.is_some_and(|t| t.starts_with('-') && t.len() > 1) {
            if !options_end && text.is_none() && arg.as_encoded_bytes().first() == Some(&b'-') {
                return Err(Usage("unknown option"));
            }
            positional.push(PathBuf::from(arg));
            continue;
        }
        match text {
            Some("--") => options_end = true,
            Some("--page") => {
                let value = rest.next().ok_or(Usage("--page needs a value"))?;
                let n = number(value, MAX_PAGE, "--page is a number from 1 to 10000")?;
                if page.replace(n).is_some() {
                    return Err(Usage("--page given twice"));
                }
            }
            Some("--dpi") => {
                let value = rest.next().ok_or(Usage("--dpi needs a value"))?;
                let n = number(value, MAX_DPI, "--dpi is a number from 1 to 2400")?;
                if dpi.replace(n).is_some() {
                    return Err(Usage("--dpi given twice"));
                }
            }
            Some("--font-dir") => {
                let value = rest.next().ok_or(Usage("--font-dir needs a value"))?;
                font_dirs.push(PathBuf::from(value));
            }
            Some("--report" | "--creator" | "--as-earlier") => {
                return Err(Usage(
                    "render does not take --report, --creator or --as-earlier",
                ));
            }
            _ => return Err(Usage("unknown option")),
        }
    }
    let (Some(page), Some(dpi)) = (page, dpi) else {
        return Err(Usage("render needs --page and --dpi"));
    };
    let mut paths = positional.into_iter();
    let (Some(input), Some(output), None) = (paths.next(), paths.next(), paths.next()) else {
        return Err(Usage("expected an input and an output"));
    };
    Ok(Action::Render(RenderJob {
        input,
        output,
        page,
        dpi,
        font_dirs,
    }))
}

/// One line on stderr, its control characters escaped (a path may hold a newline: one fault is
/// still one line). A closed stderr is no reason to fail differently.
fn say(line: &str) {
    let _ = writeln!(std::io::stderr(), "mdi-convert: {}", escape_controls(line));
}

/// Every control character (a newline, a carriage return, an escape) as `\u{..}`.
fn escape_controls(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    for c in line.chars() {
        if c.is_control() {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

/// The refusal's line (D4): the code, the page when there is one, and the detail, which names a
/// field and the value met and never page text (spec 0001 §7). `say` escapes its control
/// characters.
fn stderr_refusal(refusal: &Refusal) -> String {
    match refusal.page {
        Some(n) => format!("refused: {} on page {n}: {}", refusal.code, refusal.detail),
        None => format!("refused: {}: {}", refusal.code, refusal.detail),
    }
}

/// A fault of writing: its line, the files that stayed behind, and the exit code (4 exists, 5).
fn write_fault(e: &PublishError) -> ExitCode {
    say(&e.to_string());
    for left in &e.left_behind {
        let whose = match left.whose {
            Whose::Ours => "ours",
            Whose::NotOurs => "not ours",
        };
        say(&format!("left behind ({whose}): {}", left.path.display()));
    }
    ExitCode::from(if e.is_exists() { 4 } else { 5 })
}

/// The run of D3: early check, input, moment and search, convert, publish, exit code.
fn run(job: Job) -> ExitCode {
    // 2. The early check, before the input is read; the claims decide. Both names are checked:
    // one that exists is exit 4 even when the other's check met an I/O fault (exit 5).
    let report_path = job.report.as_deref();
    let faults: Vec<PublishError> = std::iter::once(job.output.as_path())
        .chain(report_path)
        .filter_map(|path| output::check_absent(path).err())
        .collect();
    if let Some(e) = faults
        .iter()
        .find(|e| e.is_exists())
        .or_else(|| faults.first())
    {
        return write_fault(e);
    }
    // 3. The input, whole.
    let bytes = match input::read(&job.input, MAX_INPUT_BYTES) {
        Ok(bytes) => bytes,
        Err(e) => {
            say(&format!("cannot read {}: {e}", job.input.display()));
            return ExitCode::from(5);
        }
    };
    // 4. The moment, once: the earlier output's when it has one, else the clock's; the search; the
    // conversion.
    let moment = job.as_earlier.as_deref().and_then(earlier::moment_of);
    let options = Options {
        moment: moment.unwrap_or_else(Moment::now),
        creator: job.creator,
        search: Some(Search::new(
            Dirs::platform(job.font_dirs),
            Limits::default(),
        )),
    };
    let done = match convert(&bytes, options) {
        Ok(done) => done,
        Err(bug) => {
            say(&bug.to_string());
            return ExitCode::from(1);
        }
    };
    drop(bytes);
    // 5-6. Every output due, written and claimed together.
    let mut outputs: Vec<(&Path, &[u8])> = Vec::new();
    if let Some(pdf) = &done.pdf {
        outputs.push((job.output.as_path(), pdf.as_slice()));
    }
    if let Some(path) = report_path {
        outputs.push((path, done.report.as_slice()));
    }
    if !outputs.is_empty()
        && let Err(e) = output::publish(&outputs)
    {
        return write_fault(&e);
    }
    // 7.
    match done.outcome {
        Outcome::Converted => ExitCode::SUCCESS,
        Outcome::Refused => {
            say(&done
                .refusal
                .as_ref()
                .map_or_else(|| "refused".to_owned(), stderr_refusal));
            ExitCode::from(3)
        }
    }
}

/// The run of a render: the early check, the input, the page, the PNG written without
/// overwriting, the exit code. A page past the last is a fault of the command line (exit 2), found
/// once the input is read and before anything is written.
fn run_render(job: RenderJob) -> ExitCode {
    if let Err(e) = output::check_absent(&job.output) {
        return write_fault(&e);
    }
    let bytes = match input::read(&job.input, MAX_INPUT_BYTES) {
        Ok(bytes) => bytes,
        Err(e) => {
            say(&format!("cannot read {}: {e}", job.input.display()));
            return ExitCode::from(5);
        }
    };
    let options = RenderOptions {
        page: job.page,
        dpi: job.dpi,
        search: Some(Search::new(
            Dirs::platform(job.font_dirs),
            Limits::default(),
        )),
    };
    let done = render::render(&bytes, options);
    drop(bytes);
    match done {
        Err(bug) => {
            say(&bug.to_string());
            ExitCode::from(1)
        }
        Ok(Rendered::PastEnd { pages }) => {
            say(&format!("--page past the last page ({pages})"));
            ExitCode::from(2)
        }
        Ok(Rendered::Refused(refusal)) => {
            say(&stderr_refusal(&refusal));
            ExitCode::from(3)
        }
        Ok(Rendered::Png(png)) => {
            match output::publish(&[(job.output.as_path(), png.as_slice())]) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => write_fault(&e),
            }
        }
    }
}

/// `--help`, `--version` and `--describe`: their text on stdout, exit 0. A stdout that cannot be written (a
/// closed pipe) is a write fault, exit 5, never a panic.
fn to_stdout(text: &str) -> ExitCode {
    let mut out = std::io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            say(&format!("cannot write stdout: {e}"));
            ExitCode::from(5)
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match parse(&args) {
        Ok(Action::Version) => to_stdout(&format!("{}\n", version_line())),
        Ok(Action::Help) => to_stdout(USAGE),
        Ok(Action::Describe) => to_stdout(DESCRIBE),
        Ok(Action::Convert(job)) => run(job),
        Ok(Action::Render(job)) => run_render(job),
        Err(Usage(why)) => {
            let _ = write!(std::io::stderr(), "mdi-convert: {why}\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<OsString> {
        a.iter().map(OsString::from).collect()
    }

    fn fault(a: &[&str]) -> &'static str {
        match parse(&args(a)) {
            Err(Usage(why)) => why,
            other => panic!("not a usage fault: {other:?}"),
        }
    }

    fn job(a: &[&str]) -> Job {
        match parse(&args(a)) {
            Ok(Action::Convert(job)) => job,
            other => panic!("not a job: {other:?}"),
        }
    }

    #[test]
    fn version_flag() {
        assert_eq!(parse(&args(&["--version"])), Ok(Action::Version));
        assert_eq!(
            version_line(),
            format!("mdi-convert {}", env!("CARGO_PKG_VERSION"))
        );
    }

    #[test]
    fn describe_flag() {
        assert_eq!(parse(&args(&["--describe"])), Ok(Action::Describe));
        assert!(DESCRIBE.starts_with(r#"{"contract":1,"tool":"mdi-convert","version":""#));
        assert!(DESCRIBE.ends_with("}\n"));
        assert!(USAGE.contains("--describe"));
    }

    #[test]
    fn help_flag() {
        assert_eq!(parse(&args(&["--help"])), Ok(Action::Help));
        assert!(USAGE.contains("--report"));
    }

    #[test]
    fn version_and_help_stand_alone() {
        assert!(parse(&args(&["--version", "x"])).is_err());
        assert!(parse(&args(&["x", "--help"])).is_err());
        assert!(parse(&args(&["--describe", "x"])).is_err());
        assert!(parse(&args(&["x", "--describe"])).is_err());
        assert!(parse(&args(&["--describe", "--version"])).is_err());
    }

    #[test]
    fn two_paths_make_a_job() {
        let j = job(&["a.mdi", "b.pdf"]);
        assert_eq!(j.input, PathBuf::from("a.mdi"));
        assert_eq!(j.output, PathBuf::from("b.pdf"));
        assert!(j.report.is_none() && j.font_dirs.is_empty() && j.creator.is_none());
        assert!(j.as_earlier.is_none());
    }

    #[test]
    fn options_and_paths_come_in_any_order() {
        let j = job(&[
            "--font-dir",
            "d1",
            "a.mdi",
            "--creator",
            "me 1",
            "--as-earlier",
            "old.pdf",
            "--report",
            "r.json",
            "--font-dir",
            "d2",
            "b.pdf",
        ]);
        assert_eq!(j.input, PathBuf::from("a.mdi"));
        assert_eq!(j.output, PathBuf::from("b.pdf"));
        assert_eq!(j.report, Some(PathBuf::from("r.json")));
        assert_eq!(j.font_dirs, [PathBuf::from("d1"), PathBuf::from("d2")]);
        assert_eq!(j.creator.as_deref(), Some("me 1"));
        assert_eq!(j.as_earlier, Some(PathBuf::from("old.pdf")));
    }

    #[test]
    fn no_positional_or_three_is_a_fault() {
        assert_eq!(fault(&[]), "expected an input and an output");
        assert_eq!(fault(&["a"]), "expected an input and an output");
        assert_eq!(fault(&["a", "b", "c"]), "expected an input and an output");
        assert_eq!(
            fault(&["--report", "r", "a"]),
            "expected an input and an output"
        );
    }

    #[test]
    fn an_option_without_its_value_is_a_fault() {
        assert_eq!(fault(&["a", "b", "--report"]), "--report needs a value");
        assert_eq!(fault(&["a", "b", "--font-dir"]), "--font-dir needs a value");
        assert_eq!(fault(&["a", "b", "--creator"]), "--creator needs a value");
        assert_eq!(
            fault(&["a", "b", "--as-earlier"]),
            "--as-earlier needs a value"
        );
    }

    #[test]
    fn report_creator_and_as_earlier_at_most_once() {
        assert_eq!(
            fault(&["--report", "r", "--report", "s", "a", "b"]),
            "--report given twice"
        );
        assert_eq!(
            fault(&["--creator", "x", "--creator", "y", "a", "b"]),
            "--creator given twice"
        );
        assert_eq!(
            fault(&["--as-earlier", "x", "--as-earlier", "x", "a", "b"]),
            "--as-earlier given twice"
        );
    }

    #[test]
    fn many_font_dirs_are_taken() {
        let mut a = vec!["a", "b"];
        for _ in 0..100 {
            a.extend(["--font-dir", "d"]);
        }
        assert_eq!(job(&a).font_dirs.len(), 100);
    }

    #[test]
    fn the_same_output_and_report_is_a_fault() {
        assert_eq!(
            fault(&["--report", "x", "a", "x"]),
            "the report and the output are the same path"
        );
        // Two spellings of one file meet at the claims, not here.
        assert!(parse(&args(&["--report", "./x", "a", "x"])).is_ok());
    }

    #[test]
    fn an_option_with_an_equals_sign_is_not_taken() {
        assert_eq!(fault(&["--report=r", "a", "b"]), "unknown option");
        assert_eq!(fault(&["--as-earlier=x", "a", "b"]), "unknown option");
        assert_eq!(fault(&["--bogus", "a", "b"]), "unknown option");
        assert_eq!(fault(&["-x", "a", "b"]), "unknown option");
    }

    fn render_job(a: &[&str]) -> RenderJob {
        match parse(&args(a)) {
            Ok(Action::Render(job)) => job,
            other => panic!("not a render: {other:?}"),
        }
    }

    #[test]
    fn render_takes_its_page_dpi_fonts_and_two_paths_in_any_order() {
        let j = render_job(&[
            "render",
            "a.mdi",
            "--dpi",
            "300",
            "--font-dir",
            "d1",
            "--page",
            "7",
            "b.png",
            "--font-dir",
            "d2",
        ]);
        assert_eq!((j.page, j.dpi), (7, 300));
        assert_eq!(j.input, PathBuf::from("a.mdi"));
        assert_eq!(j.output, PathBuf::from("b.png"));
        assert_eq!(j.font_dirs, [PathBuf::from("d1"), PathBuf::from("d2")]);
        // The ends of both ranges.
        let j = render_job(&["render", "--page", "10000", "--dpi", "2400", "a", "b"]);
        assert_eq!((j.page, j.dpi), (10_000, 2_400));
        let j = render_job(&["render", "--page", "01", "--dpi", "1", "a", "b"]);
        assert_eq!((j.page, j.dpi), (1, 1));
    }

    #[test]
    fn render_faults_one_a_row() {
        let page = "--page is a number from 1 to 10000";
        let dpi = "--dpi is a number from 1 to 2400";
        for bad in [
            "0",
            "10001",
            "-1",
            "+1",
            "1.5",
            "1e2",
            "",
            " 1",
            "99999999999",
        ] {
            assert_eq!(
                fault(&["render", "--page", bad, "--dpi", "9", "a", "b"]),
                page
            );
            assert_eq!(
                fault(&["render", "--page", "1", "--dpi", bad, "a", "b"]).len(),
                dpi.len()
            );
        }
        assert_eq!(
            fault(&["render", "--page", "1", "--dpi", "2401", "a", "b"]),
            dpi
        );
        assert_eq!(
            fault(&["render", "--page", "1", "--dpi", "0", "a", "b"]),
            dpi
        );
        assert_eq!(
            fault(&[
                "render", "--page", "1", "--page", "2", "--dpi", "9", "a", "b"
            ]),
            "--page given twice"
        );
        assert_eq!(
            fault(&[
                "render", "--page", "1", "--dpi", "9", "--dpi", "9", "a", "b"
            ]),
            "--dpi given twice"
        );
        assert_eq!(
            fault(&["render", "--dpi", "9", "a", "b"]),
            "render needs --page and --dpi"
        );
        assert_eq!(
            fault(&["render", "--page", "1", "a", "b"]),
            "render needs --page and --dpi"
        );
        assert_eq!(fault(&["render", "--page"]), "--page needs a value");
        assert_eq!(fault(&["render", "--dpi"]), "--dpi needs a value");
        assert_eq!(
            fault(&["render", "--page", "1", "--dpi", "9", "a"]),
            "expected an input and an output"
        );
        assert_eq!(
            fault(&["render", "--page", "1", "--dpi", "9", "a", "b", "c"]),
            "expected an input and an output"
        );
        for opt in ["--report", "--creator", "--as-earlier"] {
            assert_eq!(
                fault(&["render", opt, "x", "--page", "1", "--dpi", "9", "a", "b"]),
                "render does not take --report, --creator or --as-earlier"
            );
        }
        assert_eq!(fault(&["render", "--bogus", "a", "b"]), "unknown option");
        assert_eq!(fault(&["render", "--page=1", "a", "b"]), "unknown option");
        assert_eq!(fault(&["render", "b.png"]), "render needs --page and --dpi");
    }

    #[test]
    fn render_in_other_than_first_place_is_a_name_and_after_a_double_dash_too() {
        assert!(matches!(
            parse(&args(&["a", "render"])),
            Ok(Action::Convert(_))
        ));
        let j = job(&["--", "render", "b.pdf"]);
        assert_eq!(j.input, PathBuf::from("render"));
        assert_eq!(j.output, PathBuf::from("b.pdf"));
        // Inside render, `--` ends the options: names that start with a dash.
        let j = render_job(&["render", "--page", "1", "--dpi", "9", "--", "--page", "-b"]);
        assert_eq!(j.input, PathBuf::from("--page"));
        assert_eq!(j.output, PathBuf::from("-b"));
        // An option's value is taken whatever it starts with.
        assert_eq!(
            fault(&["render", "--page", "--", "--dpi", "9", "a", "b"]),
            "--page is a number from 1 to 10000"
        );
        let j = render_job(&[
            "render",
            "--page",
            "2",
            "--dpi",
            "9",
            "--font-dir",
            "--",
            "a",
            "b",
        ]);
        assert_eq!(j.font_dirs, [PathBuf::from("--")]);
    }

    #[test]
    fn a_double_dash_ends_the_options() {
        let j = job(&["--", "--report", "b.pdf"]);
        assert_eq!(j.input, PathBuf::from("--report"));
        assert_eq!(j.output, PathBuf::from("b.pdf"));
        assert!(j.report.is_none());
        // An option's value is taken whatever it starts with.
        let j = job(&["--report", "--", "a", "b"]);
        assert_eq!(j.report, Some(PathBuf::from("--")));
    }

    #[cfg(unix)]
    #[test]
    fn a_creator_that_is_not_utf8_is_a_fault() {
        use std::os::unix::ffi::OsStringExt;
        let bad = vec![
            OsString::from("--creator"),
            OsString::from_vec(vec![0x66, 0xff]),
            OsString::from("a"),
            OsString::from("b"),
        ];
        assert_eq!(parse(&bad), Err(Usage("--creator is not UTF-8")));
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_is_not_utf8_is_taken() {
        use std::os::unix::ffi::OsStringExt;
        let odd = OsString::from_vec(vec![0x66, 0xff]);
        let j = parse(&[odd.clone(), OsString::from("b")]);
        assert_eq!(
            j.map(|a| matches!(a, Action::Convert(j) if j.input.as_os_str() == odd)),
            Ok(true)
        );
        let j = parse(&["--as-earlier".into(), odd.clone(), "a".into(), "b".into()]);
        assert_eq!(
            j.map(|a| matches!(a, Action::Convert(j) if j.as_earlier == Some(odd.into()))),
            Ok(true)
        );
    }

    #[test]
    fn control_characters_are_escaped_to_keep_one_line() {
        assert_eq!(
            escape_controls("a\nmdi-convert: refused: x\r\u{1b}[1m\t\u{85}é"),
            "a\\u{a}mdi-convert: refused: x\\u{d}\\u{1b}[1m\\u{9}\\u{85}é"
        );
    }
}
