//! The refusal type: every code of spec 0001 §7 has its table string.

use mdi_convert::refusal::{Code, Refusal};

#[test]
fn every_code_has_the_table_string() {
    let table = [
        "not-mdi",
        "bad-container",
        "compression",
        "page-size",
        "strip-header",
        "zlib",
        "not-emf",
        "ptc-header",
        "ptc-layout",
        "ptc-coder",
        "blc-header",
        "blc-coder",
        "blct-sections",
        "blct-dict",
        "blct-positions",
        "g4-tags",
        "g4-coder",
        "too-large",
    ];
    assert_eq!(Code::ALL.len(), table.len());
    for (c, s) in Code::ALL.iter().zip(table) {
        assert_eq!(c.as_str(), s);
        assert_eq!(c.to_string(), s);
    }
}

#[test]
fn a_refusal_is_an_error_with_a_display() {
    let r = Refusal::new(Code::PageSize, "tag 296 = 1, not 2");
    let e: &dyn std::error::Error = &r;
    assert_eq!(e.to_string(), "page-size: tag 296 = 1, not 2");
}
