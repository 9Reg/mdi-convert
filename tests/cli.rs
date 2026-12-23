//! The built binary's command line, end to end (spec 0001 §4, §4.3): made-up files in, the exit
//! code, stderr and what is left in the folder read back. No real data.

mod common;
mod enc;
#[path = "common/json.rs"]
mod json;
#[path = "common/png_read.rs"]
mod png_read;
#[path = "common/pdf.rs"]
mod reader;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{Entry, PageSpec, build_tiff};
use enc::emf::{emf_of, font, text_out, word};
use enc::textlayer::{Body, text_value};
use enc::{Img, Rng, g4};
use mdi_convert::report::sha256::{Sha256, hex};
use reader::Pdf;

/// A folder of this test's own, removed (whole, it being ours) at the end.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let path = std::env::temp_dir().join(format!("mdi-cli-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("make the test folder");
        Dir(path)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.path(name);
        fs::write(&path, bytes).expect("write a test file");
        path
    }

    /// The names in the folder, sorted.
    fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(&self.0)
            .expect("read the folder")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run_os(args: &[&Path]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_mdi-convert"))
        .args(args)
        .output()
        .expect("run mdi-convert")
}

fn code(out: &std::process::Output) -> i32 {
    out.status.code().expect("exited")
}

fn stderr(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn sha(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex(&h.finish())
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn vector_page(emf: &[u8]) -> PageSpec {
    let mut page = PageSpec::new(34719, 100, 100, 0);
    page.strip = enc::emf::strip(emf);
    page
}

fn g4_page(w: usize, h: usize) -> PageSpec {
    let img = Img::random(&mut Rng::new(7), w, h, 1, 4);
    let mut page = PageSpec::new(4, w as u32, h as u32, 0);
    page.strip = g4::encode(&img).0;
    page
}

/// A one-page vector file saying "Made up".
fn good_file() -> Vec<u8> {
    let emf = emf_of(&[
        font(1, "Arial"),
        word(37, 1),
        text_out(&units("Made up"), None, 0),
    ]);
    build_tiff(&[vector_page(&emf)]).bytes
}

/// A file the container refuses (tag 259 is 5), with its own text in nothing.
fn refused_file() -> Vec<u8> {
    build_tiff(&[PageSpec::new(5, 40, 40, 100)]).bytes
}

fn text_of(pdf_key: &str) -> String {
    if let Some(lit) = pdf_key.strip_prefix('(') {
        return lit.strip_suffix(')').expect("closed").to_owned();
    }
    let hex = pdf_key.strip_prefix("<FEFF").expect("UTF-16 text");
    let hex = hex.strip_suffix('>').expect("closed");
    let u: Vec<u16> = (0..hex.len() / 4)
        .map(|i| u16::from_str_radix(&hex[4 * i..4 * i + 4], 16).expect("hex"))
        .collect();
    String::from_utf16(&u).expect("UTF-16")
}

fn creator_of(pdf: &Pdf) -> String {
    let info = pdf.only("/CreationDate");
    text_of(info.get("/Creator"))
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_mdi-convert"))
        .args(args)
        .output()
        .expect("run mdi-convert")
}

#[test]
fn version_prints_and_exits_0() {
    let out = run(&["--version"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("mdi-convert {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn describe_prints_one_json_document_and_exits_0() {
    let out = run(&["--describe"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stderr.is_empty());
    let d = json::parse(&out.stdout).expect("JSON");
    assert_eq!(
        d.keys(),
        [
            "contract",
            "tool",
            "version",
            "input",
            "output",
            "as_earlier",
            "checks"
        ]
    );
    assert_eq!(d.get("contract").u64(), 1);
    assert_eq!(d.get("tool").str(), "mdi-convert");
    assert_eq!(d.get("version").str(), env!("CARGO_PKG_VERSION"));
    assert_eq!(d.get("input").get("magic_hex").arr()[0].str(), "45502a00");
    assert_eq!(d.get("input").get("extensions").arr()[0].str(), "mdi");
    assert_eq!(d.get("output").get("extension").str(), "pdf");
    assert_eq!(*d.get("as_earlier"), json::Value::Bool(true));
    let ids: Vec<&str> = d
        .get("checks")
        .arr()
        .iter()
        .map(|c| c.get("id").str())
        .collect();
    assert_eq!(ids, ["C1", "C2", "C3", "C4", "C5", "F1", "F2"]);
    for c in d.get("checks").arr() {
        assert_eq!(c.keys(), ["id", "name", "scope", "evidence", "fail"]);
    }
    // It is the spec's §4.4 block, word for word, with this crate's version.
    let spec = include_str!("../specs/0001-mdi-to-pdf.md");
    let block = spec
        .split("### 4.4 Describe")
        .nth(1)
        .and_then(|s| s.split("```json\n").nth(1))
        .and_then(|s| s.split("```").next())
        .expect("spec 0001 §4.4: its JSON block moved");
    let json::Value::Obj(mut want) = json::parse(block.as_bytes()).expect("the spec's JSON") else {
        panic!("the spec's block is not an object");
    };
    want.iter_mut()
        .find(|(k, _)| k == "version")
        .expect("a version")
        .1 = json::Value::Str(env!("CARGO_PKG_VERSION").to_string());
    assert_eq!(d, json::Value::Obj(want));
    assert!(out.stdout.ends_with(b"}\n") && !out.stdout[..out.stdout.len() - 1].contains(&b'\n'));
    // It stands alone, like `--version`.
    assert_eq!(run(&["--describe", "x"]).status.code(), Some(2));
}

#[test]
fn help_prints_usage_and_exits_0() {
    let out = run(&["--help"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("usage:"));
}

#[test]
fn anything_else_prints_usage_to_stderr_and_exits_2() {
    let out = run(&["--bogus"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("\nusage:"));
}

#[test]
fn converts_without_a_report_and_says_nothing() {
    let d = Dir::new("plain");
    let input = d.put("in.mdi", &good_file());
    let output = d.path("out.pdf");
    let out = run_os(&[&input, &output]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert!(out.stdout.is_empty() && out.stderr.is_empty());
    assert_eq!(d.names(), ["in.mdi", "out.pdf"], "no temporary file left");
    let pdf = Pdf::parse(fs::read(&output).expect("the PDF"));
    assert_eq!(pdf.pages().len(), 1);
    let info = pdf.only("/CreationDate");
    assert!(!info.dict.contains("/Creator("), "{}", info.dict);
    let producer = format!("mdi-convert {}", env!("CARGO_PKG_VERSION"));
    assert_eq!(text_of(info.get("/Producer")), producer);
}

#[test]
fn converts_with_a_report_and_a_creator() {
    let d = Dir::new("report");
    let file = good_file();
    let input = d.put("in.mdi", &file);
    let (output, report) = (d.path("out.pdf"), d.path("rep.json"));
    let out = run_os(&[
        Path::new("--creator"),
        Path::new("made up 1.0"),
        Path::new("--report"),
        &report,
        &input,
        &output,
    ]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert!(out.stdout.is_empty() && out.stderr.is_empty());
    assert_eq!(d.names(), ["in.mdi", "out.pdf", "rep.json"]);
    let pdf_bytes = fs::read(&output).expect("the PDF");
    let rep = json::parse(&fs::read(&report).expect("the report")).expect("JSON");
    assert_eq!(rep.get("result").str(), "converted");
    assert_eq!(rep.get("input").get("sha256").str(), sha(&file));
    assert_eq!(rep.get("input").get("bytes").u64(), file.len() as u64);
    assert_eq!(rep.get("output").get("sha256").str(), sha(&pdf_bytes));
    assert_eq!(creator_of(&Pdf::parse(pdf_bytes)), "made up 1.0");
}

#[test]
fn a_creator_of_40000_characters_is_cut_not_refused() {
    let d = Dir::new("long");
    let input = d.put("in.mdi", &good_file());
    let output = d.path("out.pdf");
    let long = "c".repeat(40_000);
    let out = run_os(&[Path::new("--creator"), Path::new(&long), &input, &output]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let pdf = Pdf::parse(fs::read(&output).expect("the PDF"));
    let c = creator_of(&pdf);
    assert!(!c.is_empty() && c.len() < 40_000, "{} characters", c.len());
}

#[test]
fn an_output_that_exists_is_exit_4_and_untouched_even_with_no_input() {
    let d = Dir::new("exists");
    let output = d.put("out.pdf", b"keep me");
    let out = run_os(&[&d.path("missing.mdi"), &output]);
    assert_eq!(code(&out), 4, "{}", stderr(&out));
    assert!(out.stdout.is_empty());
    assert!(
        stderr(&out).contains("out.pdf: already exists"),
        "{}",
        stderr(&out)
    );
    assert_eq!(fs::read(&output).expect("kept"), b"keep me");
    assert_eq!(d.names(), ["out.pdf"]);
}

#[test]
fn a_report_that_exists_is_exit_4_and_no_pdf_is_written() {
    let d = Dir::new("report-exists");
    let input = d.put("in.mdi", &good_file());
    let report = d.put("rep.json", b"keep me");
    let out = run_os(&[Path::new("--report"), &report, &input, &d.path("out.pdf")]);
    assert_eq!(code(&out), 4, "{}", stderr(&out));
    assert_eq!(fs::read(&report).expect("kept"), b"keep me");
    assert_eq!(d.names(), ["in.mdi", "rep.json"]);
}

#[test]
fn an_input_missing_or_a_directory_is_exit_5() {
    let d = Dir::new("input");
    let out = run_os(&[&d.path("missing.mdi"), &d.path("out.pdf")]);
    assert_eq!(code(&out), 5, "{}", stderr(&out));
    assert!(stderr(&out).contains("cannot read"), "{}", stderr(&out));
    let sub = d.path("sub.mdi");
    fs::create_dir(&sub).expect("folder");
    let out = run_os(&[&sub, &d.path("out.pdf")]);
    assert_eq!(code(&out), 5, "{}", stderr(&out));
    assert_eq!(d.names(), ["sub.mdi"]);
}

/// N1: a device is not read to the cap (it would be refused as exit 3 after a 2 GiB read), a FIFO
/// not opened (it would wait for a writer): exit 5, nothing written.
#[cfg(unix)]
#[test]
fn an_input_that_is_not_a_regular_file_is_exit_5() {
    let d = Dir::new("input-device");
    let fifo = d.path("fifo.mdi");
    let made = Command::new("mkfifo").arg(&fifo).status().expect("mkfifo");
    assert!(made.success());
    for input in [Path::new("/dev/zero"), fifo.as_path()] {
        let out = run_os(&[
            Path::new("--report"),
            &d.path("rep.json"),
            input,
            &d.path("out.pdf"),
        ]);
        assert_eq!(code(&out), 5, "{}", stderr(&out));
        assert!(
            stderr(&out).contains("not a regular file"),
            "{}",
            stderr(&out)
        );
    }
    assert_eq!(d.names(), ["fifo.mdi"]);
}

#[test]
fn an_output_folder_that_is_missing_is_exit_5_and_nothing_is_left() {
    let d = Dir::new("no-folder");
    let input = d.put("in.mdi", &good_file());
    let out = run_os(&[&input, &d.path("nope").join("out.pdf")]);
    assert_eq!(code(&out), 5, "{}", stderr(&out));
    assert!(stderr(&out).contains("cannot write"), "{}", stderr(&out));
    assert_eq!(d.names(), ["in.mdi"]);
}

#[test]
fn a_report_folder_missing_rolls_the_pdf_back() {
    let d = Dir::new("rollback");
    let input = d.put("in.mdi", &good_file());
    let out = run_os(&[
        Path::new("--report"),
        &d.path("nope").join("rep.json"),
        &input,
        &d.path("out.pdf"),
    ]);
    assert_eq!(code(&out), 5, "{}", stderr(&out));
    assert_eq!(d.names(), ["in.mdi"], "no PDF and no temporary file left");
}

#[test]
fn two_spellings_of_one_path_meet_at_the_claims_exit_4() {
    let d = Dir::new("spellings");
    let input = d.put("in.mdi", &good_file());
    fs::create_dir(d.path("sub")).expect("folder");
    let out = run_os(&[
        Path::new("--report"),
        &d.path("sub").join("..").join("same"),
        &input,
        &d.path("same"),
    ]);
    assert_eq!(code(&out), 4, "{}", stderr(&out));
    assert_eq!(d.names(), ["in.mdi", "sub"], "the first claim removed");
}

#[test]
fn a_refused_file_with_a_report_is_exit_3_with_the_report_and_no_pdf() {
    let d = Dir::new("refused");
    let input = d.put("in.mdi", &refused_file());
    let (output, report) = (d.path("out.pdf"), d.path("rep.json"));
    let out = run_os(&[Path::new("--report"), &report, &input, &output]);
    assert_eq!(code(&out), 3, "{}", stderr(&out));
    assert!(out.stdout.is_empty());
    assert_eq!(
        stderr(&out),
        "mdi-convert: refused: compression on page 1: 5\n"
    );
    assert_eq!(d.names(), ["in.mdi", "rep.json"]);
    let rep = json::parse(&fs::read(&report).expect("the report")).expect("JSON");
    assert_eq!(rep.get("result").str(), "refused");
    assert_eq!(rep.get("refusal").get("code").str(), "compression");
}

#[test]
fn a_refused_file_without_a_report_is_exit_3_and_writes_nothing() {
    let d = Dir::new("refused-bare");
    let input = d.put("in.mdi", &refused_file());
    let out = run_os(&[&input, &d.path("out.pdf")]);
    assert_eq!(code(&out), 3, "{}", stderr(&out));
    assert_eq!(d.names(), ["in.mdi"]);
}

#[test]
fn a_refused_file_whose_report_cannot_be_written_is_exit_5() {
    let d = Dir::new("refused-5");
    let input = d.put("in.mdi", &refused_file());
    let out = run_os(&[
        Path::new("--report"),
        &d.path("nope").join("rep.json"),
        &input,
        &d.path("out.pdf"),
    ]);
    assert_eq!(code(&out), 5, "{}", stderr(&out));
}

#[test]
fn usage_faults_are_exit_2_before_anything_is_read_or_written() {
    let d = Dir::new("usage");
    let input = d.put("in.mdi", &good_file());
    let (output, report) = (d.path("out.pdf"), d.path("rep.json"));
    let faults: [Vec<&Path>; 7] = [
        vec![&input],
        vec![Path::new("--report"), &report, &input, &report],
        vec![
            Path::new("--report"),
            &report,
            Path::new("--report"),
            &report,
            &input,
            &output,
        ],
        vec![Path::new("render"), &input, &output],
        vec![Path::new("--report=x"), &input, &output],
        vec![&input, &output, Path::new("--as-earlier")],
        vec![
            Path::new("--as-earlier"),
            &input,
            Path::new("--as-earlier"),
            &input,
            &input,
            &output,
        ],
    ];
    for args in &faults {
        let out = run_os(args);
        assert_eq!(code(&out), 2, "{args:?}: {}", stderr(&out));
        assert!(out.stdout.is_empty());
        assert!(stderr(&out).contains("usage:"));
    }
    assert_eq!(d.names(), ["in.mdi"]);
}

#[test]
fn a_double_dash_ends_the_options() {
    let d = Dir::new("dashes");
    let input = d.put("--report", &good_file());
    let output = d.path("out.pdf");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mdi-convert"));
    let out = cmd
        .current_dir(&d.0)
        .args(["--", "--report"])
        .arg("out.pdf")
        .output()
        .expect("run");
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert!(output.exists() && input.exists());
}

#[test]
fn a_font_dir_reaches_the_search() {
    let d = Dir::new("fontdir");
    let fonts = d.path("fonts");
    fs::create_dir(&fonts).expect("folder");
    // The made-up font names itself with name ID 6; the search finds by IDs 1, 16 and 4.
    let mut ttf = reader::ttf(4, 0, 1000, "Zzmade Face");
    let record = [0u8, 3, 0, 1, 4, 9, 0, 6];
    let at = ttf
        .windows(8)
        .position(|w| w == record)
        .expect("name record");
    ttf[at + 7] = 1;
    fs::write(fonts.join("made.ttf"), ttf).expect("font");
    let emf = emf_of(&[
        font(1, "Zzmade Face"),
        word(37, 1),
        text_out(&units("ab"), None, 0),
    ]);
    let input = d.put("in.mdi", &build_tiff(&[vector_page(&emf)]).bytes);
    let report = d.path("rep.json");
    let out = run_os(&[
        Path::new("--font-dir"),
        &fonts,
        Path::new("--report"),
        &report,
        &input,
        &d.path("out.pdf"),
    ]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let rep = json::parse(&fs::read(&report).expect("report")).expect("JSON");
    let page = &rep.get("pages").arr()[0];
    let face = &page.get("fonts").arr()[0];
    assert_eq!(face.get("emf_name").str(), "Zzmade Face");
    assert_eq!(face.get("found").str(), "font-dir");
}

const MARK: &str = "ZQXJ made up marker";

/// A file with the marker in every text place: an EMF's font name and text, tag 37679 and the
/// 37681 layer of a picture page; with `refuse`, a last page that is refused.
fn marked_file(refuse: bool) -> Vec<u8> {
    let emf = emf_of(&[font(1, MARK), word(37, 1), text_out(&units(MARK), None, 0)]);
    let body = Body::new(MARK);
    let pic = g4_page(64, 32)
        .add(Entry::bytes(37679, 7, &text_value(MARK)))
        .add(Entry::bytes(37681, 7, &body.tag()));
    let mut pages = vec![vector_page(&emf), pic];
    if refuse {
        pages.push(PageSpec::new(5, 40, 40, 100));
    }
    build_tiff(&pages).bytes
}

fn holds_marker(bytes: &[u8]) -> bool {
    let utf16: Vec<u8> = MARK.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let has = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
    has(MARK.as_bytes()) || has(&utf16) || has(b"ZQXJ")
}

#[test]
fn stderr_never_holds_page_text() {
    let d = Dir::new("marker");
    let mut files = vec![marked_file(false), marked_file(true)];
    // The marked file damaged here and there.
    let whole = marked_file(false);
    for at in (0..whole.len()).step_by(whole.len() / 12 + 1) {
        let mut damaged = whole.clone();
        if let Some(b) = damaged.get_mut(at) {
            *b ^= 0xA5;
        }
        files.push(damaged);
    }
    files.push(whole[..whole.len() / 2].to_vec());
    for (i, file) in files.iter().enumerate() {
        let input = d.put("in.mdi", file);
        // Converted, refused, damaged; then the output that exists; then a report that cannot go.
        let output = d.path(&format!("out{i}.pdf"));
        let outs = [
            run_os(&[&input, &output]),
            run_os(&[&input, &output]),
            run_os(&[
                Path::new("--report"),
                &d.path("nope").join("r.json"),
                &input,
                &d.path(&format!("o2-{i}.pdf")),
            ]),
        ];
        for out in &outs {
            assert!(
                matches!(code(out), 0 | 3 | 4 | 5),
                "file {i}: exit {}: {}",
                code(out),
                stderr(out)
            );
            assert!(!holds_marker(&out.stderr), "file {i}: {}", stderr(out));
            assert!(!holds_marker(&out.stdout));
        }
    }
    let fault = run_os(&[&d.path("no such.mdi"), &d.path("x.pdf")]);
    assert!(!holds_marker(&fault.stderr));
}

/// N2: a path holding a newline is written with it escaped: one fault is one line, and no line
/// can be forged by a name.
#[cfg(unix)]
#[test]
fn a_newline_in_a_path_stays_on_one_line() {
    let d = Dir::new("newline");
    let input = d.put("in.mdi", &good_file());
    let output = d.put("a\nmdi-convert: refused: fake.pdf", b"keep me");
    let out = run_os(&[&input, &output]);
    assert_eq!(code(&out), 4, "{}", stderr(&out));
    let err = stderr(&out);
    assert_eq!(err.lines().count(), 1, "{err}");
    assert!(
        err.ends_with("/a\\u{a}mdi-convert: refused: fake.pdf: already exists\n"),
        "{err}"
    );
    assert_eq!(fs::read(&output).expect("kept"), b"keep me");
}

/// N7: `--help` and `--version` into a pipe nobody reads: exit 5 with one line, never a panic.
#[test]
fn help_and_version_into_a_closed_pipe_are_exit_5_not_a_panic() {
    for flag in ["--help", "--version", "--describe"] {
        let (reader, writer) = std::io::pipe().expect("pipe");
        drop(reader);
        let out = Command::new(env!("CARGO_BIN_EXE_mdi-convert"))
            .arg(flag)
            .stdout(writer)
            .stderr(std::process::Stdio::piped())
            .output()
            .expect("run");
        assert_eq!(code(&out), 5, "{flag}: {}", stderr(&out));
        assert!(stderr(&out).starts_with("mdi-convert: cannot write stdout: "));
        assert_eq!(stderr(&out).lines().count(), 1);
    }
}

/// N8: the early check decides 4 before 5: a report that exists is exit 4 even when the output's
/// own check meets an I/O fault (its folder is a file).
#[test]
fn the_early_check_prefers_exists_over_an_io_fault() {
    let d = Dir::new("early-order");
    let input = d.put("in.mdi", &good_file());
    let report = d.put("rep.json", b"keep me");
    let file = d.put("f", b"x");
    let out = run_os(&[Path::new("--report"), &report, &input, &file.join("o.pdf")]);
    assert_eq!(code(&out), 4, "{}", stderr(&out));
    assert!(
        stderr(&out).contains("rep.json: already exists"),
        "{}",
        stderr(&out)
    );
    assert_eq!(d.names(), ["f", "in.mdi", "rep.json"]);
}

/// N10: `render` in first place is the subcommand; an input named `render` is given after `--`.
#[test]
fn an_input_named_render_is_given_after_a_double_dash() {
    let d = Dir::new("render-name");
    d.put("render", &good_file());
    let bare = Command::new(env!("CARGO_BIN_EXE_mdi-convert"))
        .current_dir(&d.0)
        .args(["render", "out.pdf"])
        .output()
        .expect("run");
    assert_eq!(code(&bare), 2, "{}", stderr(&bare));
    assert!(stderr(&bare).contains("render needs --page and --dpi"));
    assert_eq!(d.names(), ["render"]);
    let out = Command::new(env!("CARGO_BIN_EXE_mdi-convert"))
        .current_dir(&d.0)
        .args(["--", "render", "out.pdf"])
        .output()
        .expect("run");
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert_eq!(d.names(), ["out.pdf", "render"]);
}

// ---- render (spec 0001 §4.2) ----

fn render_run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_mdi-convert"))
        .arg("render")
        .args(args)
        .output()
        .expect("run mdi-convert render")
}

/// A two-page file of picture pages, 40 x 24 and 30 x 30 pixels at 300 dpi.
fn picture_file() -> Vec<u8> {
    build_tiff(&[g4_page(40, 24), g4_page(30, 30)]).bytes
}

#[test]
fn render_writes_a_png_that_reads_back_and_says_nothing() {
    let d = Dir::new("render-ok");
    let input = d.put("in.mdi", &picture_file());
    let out_path = d.path("out.png");
    let (i, o) = (input.to_str().unwrap(), out_path.to_str().unwrap());
    let out = render_run(&["--page", "1", "--dpi", "300", i, o]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert!(out.stdout.is_empty() && out.stderr.is_empty());
    let png = png_read::decode(&fs::read(&out_path).unwrap()).expect("a PNG");
    assert_eq!((png.width, png.height), (40, 24));
    assert_eq!(png.srgb, [0]);
    assert_eq!(png.kinds_text(), "IHDR sRGB IDAT IEND");
    // Another page at another dpi; options after the paths.
    let second = d.path("second.png");
    let out = render_run(&[i, second.to_str().unwrap(), "--dpi", "150", "--page", "2"]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let png = png_read::decode(&fs::read(&second).unwrap()).expect("a PNG");
    assert_eq!((png.width, png.height), (15, 15));
    assert_eq!(d.names(), ["in.mdi", "out.png", "second.png"]);
}

#[test]
fn render_never_overwrites_exit_4_even_with_no_input() {
    let d = Dir::new("render-exists");
    let out_path = d.put("out.png", b"mine");
    let missing = d.path("missing.mdi");
    let out = render_run(&[
        "--page",
        "1",
        "--dpi",
        "300",
        missing.to_str().unwrap(),
        out_path.to_str().unwrap(),
    ]);
    assert_eq!(code(&out), 4, "{}", stderr(&out));
    assert_eq!(fs::read(&out_path).unwrap(), b"mine");
    // And after the input is read: a name made between is the claim's to refuse; the early check
    // already covers a name that is there.
    let input = d.put("in.mdi", &picture_file());
    let out = render_run(&[
        "--page",
        "1",
        "--dpi",
        "300",
        input.to_str().unwrap(),
        out_path.to_str().unwrap(),
    ]);
    assert_eq!(code(&out), 4);
    assert_eq!(fs::read(&out_path).unwrap(), b"mine");
    assert_eq!(d.names(), ["in.mdi", "out.png"]);
}

#[test]
fn render_usage_faults_are_exit_2_one_a_row_and_nothing_is_read_or_written() {
    let d = Dir::new("render-usage");
    let input = d.put("in.mdi", &picture_file());
    let (i, o) = (input.to_str().unwrap(), d.path("out.png"));
    let o = o.to_str().unwrap();
    let faults: Vec<Vec<&str>> = vec![
        vec![i, o],
        vec!["--page", "1", i, o],
        vec!["--dpi", "300", i, o],
        vec!["--page", "0", "--dpi", "300", i, o],
        vec!["--page", "10001", "--dpi", "300", i, o],
        vec!["--page", "1", "--dpi", "0", i, o],
        vec!["--page", "1", "--dpi", "2401", i, o],
        vec!["--page", "1x", "--dpi", "300", i, o],
        vec!["--page", "1", "--page", "1", "--dpi", "300", i, o],
        vec!["--page", "1", "--dpi", "300", "--dpi", "300", i, o],
        vec!["--page", "1", "--dpi", "300", "--report", "r.json", i, o],
        vec!["--page", "1", "--dpi", "300", "--creator", "x", i, o],
        vec!["--page", "1", "--dpi", "300", "--as-earlier", "x", i, o],
        vec!["--page", "1", "--dpi", "300", "--page=1", i, o],
        vec!["--page", "1", "--dpi", "300", i],
        vec!["--page", "1", "--dpi", "300", i, o, o],
    ];
    for args in &faults {
        let out = render_run(args);
        assert_eq!(code(&out), 2, "{args:?}: {}", stderr(&out));
        assert!(out.stdout.is_empty());
        assert!(stderr(&out).contains("usage:"), "{args:?}");
        assert_eq!(stderr(&out).matches("mdi-convert: ").count(), 1, "{args:?}");
    }
    assert_eq!(d.names(), ["in.mdi"]);
}

#[test]
fn a_page_past_the_last_is_exit_2_on_one_line_and_nothing_is_written() {
    let d = Dir::new("render-past");
    let input = d.put("in.mdi", &picture_file());
    let o = d.path("out.png");
    let out = render_run(&[
        "--page",
        "3",
        "--dpi",
        "300",
        input.to_str().unwrap(),
        o.to_str().unwrap(),
    ]);
    assert_eq!(code(&out), 2);
    assert_eq!(stderr(&out), "mdi-convert: --page past the last page (2)\n");
    assert_eq!(d.names(), ["in.mdi"]);
}

#[test]
fn render_refusals_are_exit_3_with_their_code_and_no_png() {
    let d = Dir::new("render-refused");
    let o = d.path("out.png");
    let o = o.to_str().unwrap();
    // The container refuses.
    let bad = d.put("bad.mdi", &refused_file());
    let out = render_run(&["--page", "1", "--dpi", "300", bad.to_str().unwrap(), o]);
    assert_eq!(code(&out), 3, "{}", stderr(&out));
    assert!(
        stderr(&out).starts_with("mdi-convert: refused: "),
        "{}",
        stderr(&out)
    );
    // The page asked for is too large at that dpi: its page, before anything is decoded.
    let ok = d.put("ok.mdi", &picture_file());
    let out = render_run(&["--page", "2", "--dpi", "2400", ok.to_str().unwrap(), o]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let big = d.put(
        "big.mdi",
        &build_tiff(&[PageSpec::new(4, 12_000, 10_000, 10)]).bytes,
    );
    let o2 = d.path("big.png");
    let out = render_run(&[
        "--page",
        "1",
        "--dpi",
        "301",
        big.to_str().unwrap(),
        o2.to_str().unwrap(),
    ]);
    assert_eq!(code(&out), 3, "{}", stderr(&out));
    assert!(
        stderr(&out).starts_with("mdi-convert: refused: too-large on page 1: "),
        "{}",
        stderr(&out)
    );
    assert!(!o2.exists());
    assert_eq!(d.names(), ["bad.mdi", "big.mdi", "ok.mdi", "out.png"]);
}

#[test]
fn render_input_and_output_faults_are_exit_5() {
    let d = Dir::new("render-io");
    let o = d.path("out.png");
    let missing = d.path("missing.mdi");
    let out = render_run(&[
        "--page",
        "1",
        "--dpi",
        "300",
        missing.to_str().unwrap(),
        o.to_str().unwrap(),
    ]);
    assert_eq!(code(&out), 5, "{}", stderr(&out));
    let input = d.put("in.mdi", &picture_file());
    let no_folder = d.path("nowhere").join("out.png");
    let out = render_run(&[
        "--page",
        "1",
        "--dpi",
        "300",
        input.to_str().unwrap(),
        no_folder.to_str().unwrap(),
    ]);
    assert_eq!(code(&out), 5, "{}", stderr(&out));
    assert_eq!(d.names(), ["in.mdi"]);
}

#[test]
fn a_vector_page_is_drawn_to_a_png_exit_0() {
    let d = Dir::new("render-vector");
    let input = d.put("in.mdi", &good_file());
    let o = d.path("out.png");
    let out = render_run(&[
        "--page",
        "1",
        "--dpi",
        "72",
        input.to_str().unwrap(),
        o.to_str().unwrap(),
    ]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert_eq!(d.names(), ["in.mdi", "out.png"]);
}
