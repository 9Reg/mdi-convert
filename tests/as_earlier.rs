//! `--as-earlier` with the built binary (spec 0001 §4.1, §6.2): the moment of an earlier output is
//! written again, and a file that names none leaves the clock. No real data.

mod common;
mod enc;
#[path = "common/json.rs"]
mod json;

use std::ffi::OsStr;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use common::{Entry, PageSpec, build_tiff};
use enc::emf::{emf_of, font, text_out, word};
use enc::{Img, Rng, g4};
use mdi_convert::date::Moment;

/// What the writer writes in Info, at a moment no clock gives again.
const FORM: &[u8] = b"/ModDate(D:20200229123456Z)";
const FORM_MOMENT: &str = "2020-02-29T12:34:56+00:00";

/// A folder of this test's own, removed (whole, it being ours) at the end.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let path = std::env::temp_dir().join(format!("mdi-earlier-{}-{name}", std::process::id()));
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
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Runs the binary; one that does not end (it waits for a FIFO's writer) is killed and fails.
fn run<S: AsRef<OsStr>>(args: &[S]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_mdi-convert"))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run mdi-convert");
    let start = Instant::now();
    while child.try_wait().expect("wait").is_none() {
        if start.elapsed() > Duration::from_secs(120) {
            child.kill().expect("kill");
            panic!("mdi-convert did not end");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    child.wait_with_output().expect("its output")
}

/// Converts, which must succeed with nothing said; the PDF's bytes.
fn convert(input: &Path, output: &Path, options: &[&OsStr]) -> Vec<u8> {
    let mut args = options.to_vec();
    args.extend([input.as_os_str(), output.as_os_str()]);
    let out = run(&args);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(
        out.stdout.is_empty() && out.stderr.is_empty(),
        "something was said: {out:?}"
    );
    fs::read(output).expect("the PDF")
}

/// A file of a vector page with text and a picture page, with this date on its first page.
fn made_up_file(date: Option<&[u8]>) -> Vec<u8> {
    let text: Vec<u16> = "Made up".encode_utf16().collect();
    let emf = emf_of(&[font(1, "Arial"), word(37, 1), text_out(&text, None, 0)]);
    let mut vector = PageSpec::new(34719, 100, 100, 0);
    vector.strip = enc::emf::strip(&emf);
    if let Some(date) = date {
        vector = vector.add(Entry::bytes(306, 2, date));
    }
    let mut picture = PageSpec::new(4, 40, 30, 0);
    picture.strip = g4::encode(&Img::random(&mut Rng::new(7), 40, 30, 1, 4)).0;
    build_tiff(&[vector, picture]).bytes
}

#[test]
fn an_own_pdf_gives_its_bytes_again_with_and_without_a_date_of_the_file() {
    let d = Dir::new("again");
    let creator = [OsStr::new("--creator"), OsStr::new("made up 1.0")];
    let files = [
        ("dated", made_up_file(Some(b"2005:03:01 10:22:31\0"))),
        ("undated", made_up_file(None)),
    ];
    let first = files.map(|(name, bytes)| {
        let input = d.put(&format!("{name}.mdi"), &bytes);
        let earlier = d.path(&format!("{name}.pdf"));
        let pdf = convert(&input, &earlier, &creator);
        (name, input, earlier, pdf)
    });
    // The clock is another second from here on, so the option is what gives the bytes again.
    std::thread::sleep(Duration::from_millis(1_100));
    for (name, input, earlier, pdf) in first {
        let by_clock = convert(&input, &d.path(&format!("{name}-clock.pdf")), &creator);
        assert!(by_clock != pdf, "{name}: the clock did not move");
        let mut options = creator.to_vec();
        options.extend([OsStr::new("--as-earlier"), earlier.as_os_str()]);
        let again = convert(&input, &d.path(&format!("{name}-again.pdf")), &options);
        assert!(again == pdf, "{name}: other bytes");
        assert!(fs::read(&earlier).expect("kept") == pdf, "{name}: written");
        // Only the moment is the earlier file's: another creator is written as given.
        let options = [
            OsStr::new("--as-earlier"),
            earlier.as_os_str(),
            OsStr::new("--creator"),
            OsStr::new("made up 2.0"),
        ];
        let other = convert(&input, &d.path(&format!("{name}-other.pdf")), &options);
        assert!(other != pdf, "{name}: the earlier creator");
    }
}

/// Converts with this earlier file and a report; the moment the report says was written, with the
/// clock's before and after the run.
fn modified(d: &Dir, input: &Path, earlier: &Path, name: &str) -> [String; 3] {
    let (output, report) = (
        d.path(&format!("{name}.pdf")),
        d.path(&format!("{name}.json")),
    );
    let before = Moment::now().to_string();
    convert(
        input,
        &output,
        &[
            OsStr::new("--as-earlier"),
            earlier.as_os_str(),
            OsStr::new("--report"),
            report.as_os_str(),
        ],
    );
    let after = Moment::now().to_string();
    let report = json::parse(&fs::read(&report).expect("the report")).expect("JSON");
    assert_eq!(report.get("report_version").u64(), 2);
    let modified = report.get("dates").get("modified").str().to_owned();
    // The PDF says what the report says.
    let digits: String = modified
        .chars()
        .filter(char::is_ascii_digit)
        .take(14)
        .collect();
    let key = format!("/ModDate(D:{digits}Z)");
    let pdf = fs::read(&output).expect("the PDF");
    assert!(pdf.windows(key.len()).any(|w| w == key.as_bytes()), "{key}");
    [before, modified, after]
}

fn assert_clock(d: &Dir, input: &Path, earlier: &Path, name: &str) {
    let [before, modified, after] = modified(d, input, earlier, name);
    assert!(
        before <= modified && modified <= after,
        "{name}: {modified} is not the clock's ({before} to {after})"
    );
}

#[test]
fn a_file_without_one_whole_moment_gives_the_clock_and_says_nothing() {
    let d = Dir::new("forms");
    let input = d.put("in.mdi", &made_up_file(None));
    // The form alone is enough, so each file below fails by its own fault.
    let good = d.put("good", FORM);
    let [_, got, _] = modified(&d, &input, &good, "good-out");
    assert_eq!(got, FORM_MOMENT);

    let two = [FORM, b" /ModDate(D:20200229123457Z)"].concat();
    let beside = [FORM, b" /ModDate(D:20200229123456+01'00)"].concat();
    let bad: [(&str, &[u8]); 11] = [
        ("empty", b""),
        ("none", b"%PDF-1.7 and no date"),
        ("day", b"/ModDate(D:20200230123456Z)"),
        ("hour", b"/ModDate(D:20200229243456Z)"),
        ("letters", b"/ModDate(D:2020022912345xZ)"),
        ("zone", b"/ModDate(D:20200229123456+00'00)"),
        ("before-1970", b"/ModDate(D:19691231235959Z)"),
        ("cut", &FORM[..FORM.len() - 1]),
        ("cut-key", b"/ModDate"),
        ("two", &two),
        ("beside", &beside),
    ];
    for (name, bytes) in bad {
        let earlier = d.put(name, bytes);
        assert_clock(&d, &input, &earlier, &format!("{name}-out"));
        assert_eq!(fs::read(&earlier).expect("kept"), bytes, "{name}");
    }
}

#[cfg(unix)]
#[test]
fn what_is_not_a_readable_regular_file_of_the_cap_gives_the_clock() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let d = Dir::new("files");
    let input = d.put("in.mdi", &made_up_file(None));
    let good = d.put("good", FORM);
    let clock = |earlier: &Path, name: &str| assert_clock(&d, &input, earlier, name);

    clock(&d.path("missing"), "missing-out");
    clock(Path::new(""), "empty-name-out");
    clock(&good.join("below-a-file"), "below-out");
    clock(&d.0, "folder-out");
    clock(Path::new("/dev/zero"), "device-out");

    symlink(&good, d.path("link")).expect("a link");
    clock(&d.path("link"), "link-out");

    let fifo = d.path("fifo");
    let made = Command::new("mkfifo").arg(&fifo).status().expect("mkfifo");
    assert!(made.success());
    clock(&fifo, "fifo-out");

    // One with a writer and the form in it is not even read: what was put in first still comes out first.
    let mut held = fs::File::options()
        .read(true)
        .write(true)
        .open(&fifo)
        .expect("open");
    held.write_all(FORM).expect("the form");
    clock(&fifo, "held-fifo-out");
    held.write_all(&[0; FORM.len()]).expect("what follows");
    let mut first = [0; FORM.len()];
    held.read_exact(&mut first).expect("what is in it");
    assert_eq!(first, FORM, "the FIFO was read");

    // One byte over 3 GiB, all but the form a hole.
    let large = d.put("large", FORM);
    let file = fs::File::options().write(true).open(&large).expect("open");
    file.set_len(3 * 1024 * 1024 * 1024 + 1).expect("a hole");
    clock(&large, "large-out");

    // Root reads it all the same, so only where the mode holds.
    let closed = d.put("closed", FORM);
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).expect("chmod");
    if fs::File::open(&closed).is_err() {
        clock(&closed, "closed-out");
    }
}

#[test]
fn the_earlier_file_as_the_output_or_the_report_is_exit_4_and_untouched() {
    let d = Dir::new("same");
    let input = d.put("in.mdi", &made_up_file(None));
    let earlier = d.put("earlier.pdf", FORM);
    let other = d.path("out.pdf");
    let option = OsStr::new("--as-earlier");
    for args in [
        vec![
            option,
            earlier.as_os_str(),
            input.as_os_str(),
            earlier.as_os_str(),
        ],
        vec![
            option,
            earlier.as_os_str(),
            OsStr::new("--report"),
            earlier.as_os_str(),
            input.as_os_str(),
            other.as_os_str(),
        ],
    ] {
        let out = run(&args);
        assert_eq!(out.status.code(), Some(4), "{out:?}");
        assert_eq!(fs::read(&earlier).expect("kept"), FORM);
        assert!(!other.exists());
    }
}
