#!/usr/bin/env python3
"""Builds the release licence record (spec 0003) from finished release builds.

Called by scripts/build-release.sh, inside the build image, after it has built every target with
`RUSTFLAGS=-Csave-temps ZIG_VERBOSE_LINK=1 cargo zigbuild`. For each target it is given the cargo
target directory and the build log. It then:

  1. finds zig's final link command in the log and replays it: for the two static musl builds
     zig's `ld.lld` with `-Map=`; for macOS zig's own Mach-O linker through `zig cc`, then the
     same `rust-objcopy --strip-all` rustc ran. Each replay must be byte-identical to the shipped
     binary, which ties the evidence to the real link;
  2. checks every linker input is one the record covers, and what links dynamically (nothing on
     Linux; on macOS only the system's libSystem, libiconv and libcharset, not shipped);
  3. writes mdi-convert/<arch>/mdi-convert and third-party/mdi-convert-<arch>/ (entries.tsv,
     licenses/, source/), one BUILD_INFO.txt for all targets, and SHA256SUMS.

Any check that fails stops the release: a record that is wrong is worse than none.

Adapted from ../fpx-convert/scripts/licence-record.py (fpx-convert spec 0002), which solved this for
two static musl targets; the macOS replay, the patched krilla, the compiled-in fonts and ICC
profiles, the private project licence and the notices for code the crates took from elsewhere are
this repo's.

Usage: licence-record.py <out-dir> <source-archive> <triple>:<arch>:<cargo-target-dir>:<log> ...
       licence-record.py --self-test     (the licence-text check on crafted cases)

The image's copy of the repository has no .git: the host read the commit (MDI_COMMIT), checked the
tree was clean, and made <source-archive> with `git archive`; it is checked here against the tree
that was built.

mdi-convert's own licence (spec 0003 §9): while Cargo.toml has no `license`, mdi-convert is private
(9Reg, 2026-11-22): its line carries LicenseRef-mdi-convert-private, its text is
LICENSES/LicenseRef-mdi-convert-private.txt, and its own source archive is not put in source/. Once
Cargo.toml has a `license`, the line carries it, the root licence file(s) ship, and the archive goes
in source/.

MDI_LICENSE_FOR_TEST / MDI_LICENSE_FILE_FOR_TEST: a licence expression and the path (relative to
the repo root) of its text, standing in while Cargo.toml has no `license`. The build is then marked
TEST BUILD in BUILD_INFO.txt and scripts/publish-dist.sh refuses it.
"""

import gzip
import hashlib
import io
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
import tomllib
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
NAME = "mdi-convert"

# Upstream sources, tied to the pinned versions. A pin changes -> these must be re-derived. The
# values are fpx-convert's (same rustc, zig and cargo-zigbuild pins; its 2026-10-15 investigation
# compared zig's bundled copies with these tarballs file by file).
RUST_SOURCES = {
    "1.98.1": (
        "https://static.rust-lang.org/dist/rustc-1.98.1-src.tar.xz",
        "be1816e7f6c40abb90245ad6e024bed2a7e88d7dda4561e4d5470207df616b9f",
    ),
}
ZIG_BUNDLED = {
    "0.13.0": {
        "clang": "18.1.6",
        "musl": (
            "1.2.5",
            "https://musl.libc.org/releases/musl-1.2.5.tar.gz",
            "a9a118bbe84d8764da0ea0d28b3ab3fae8477fc7e4085d90102b8596fc7c75e4",
        ),
        "libunwind": (
            "18.1.6",
            "https://github.com/llvm/llvm-project/releases/download/llvmorg-18.1.6/"
            "libunwind-18.1.6.src.tar.xz",
            "7ed4651612a5c07aadfda38fdbd4e7e786877826790b5d74ce30edd638eb00b3",
        ),
        # zig's compiler-rt is zig's own code (lib/compiler_rt), so its source is zig's.
        "compiler_rt": (
            "0.13.0",
            "https://ziglang.org/download/0.13.0/zig-0.13.0.tar.xz",
            "06c73596beeccb71cc073805bdb9c0e05764128f16478fa53bf17dfabc1d4318",
        ),
    },
}
MUSL_LICENCE = "MIT"
LIBUNWIND_LICENCE = "Apache-2.0 WITH LLVM-exception AND (NCSA OR MIT)"
# zig's MIT, plus LLVM's for the functions ported from LLVM's compiler-rt (spec 0003 §12).
COMPILER_RT_LICENCE = "MIT AND Apache-2.0 WITH LLVM-exception"
STD_LICENCE = "MIT OR Apache-2.0"

# krilla 0.8.2 is vendored with a patch (spec 0001 §9), so it is not the crates.io crate. The crate
# as published has no licence file at its root; its repository has them, at the commit the crate
# was published from (.cargo_vcs_info.json). They are kept in vendor/krilla-licence/, pinned here.
KRILLA_VERSION = "0.8.2"
KRILLA_PATCH = "vendor/krilla-0.8.2.patch"
KRILLA_REPO_FILES = "https://raw.githubusercontent.com/LaurenzV/krilla/" \
    "3ffdf0588cf98050aad6edba51ca70162e1fb5b5/"
KRILLA_LICENCE_FILES = {
    "LICENSE_MIT": "9d1eb142840c7acfd5511b4dd298cece3f0053f5809228906445cd8a3365592f",
    "LICENSE_APACHE": "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30",
    "NOTICE.md": "7aa87a70e18c9c160b5a14e24b46a8e407858b21fed635920c701657b4bd7976",
}
# krilla compiles these ICC profiles in (src/configure/version.rs), from
# saucecontrol/Compact-ICC-Profiles, CC0-1.0 (icc/LICENSE).
ICC_PROFILES = ["sGrey-v2-magic.icc", "sGrey-v4.icc", "sRGB-v2-magic.icc", "sRGB-v4.icc"]
ICC_LICENCE = "CC0-1.0"
LIBERATION_LICENCE = "OFL-1.1"

# mdi-convert is private until 9Reg sets a licence (spec 0003 §9, 9Reg 2026-11-22). Its text is these
# two sentences, checked byte for byte.
PRIVATE_LICENCE = "LicenseRef-mdi-convert-private"
PRIVATE_LICENCE_FILE = f"LICENSES/{PRIVATE_LICENCE}.txt"
PRIVATE_LICENCE_TEXT = (b"mdi-convert. All rights reserved. No licence to this software is granted.\n"
                        b"This covers mdi-convert's own code only; the third-party components named in "
                        b"entries.tsv are under their own licences.\n")

# Code the crates say they took from elsewhere (spec 0003 §7, §11) whose licence text or copyright
# line the crate's own files do not carry. Each origin gets one line per crate it is compiled into,
# component "<name> (in <crate>)", source the crate's. Its texts are the upstream files below,
# fetched at a tag or commit and pinned by SHA-256, and a NOTICE written here (which code, whose,
# where the text came from), all in vendor/notices/<slug>/, shipped as licenses/<slug>-<file>. A
# crate named here that is linked at another version stops the build: its origins are re-read.
NOTICES = "vendor/notices"
_GH = "https://raw.githubusercontent.com/"
ORIGINS = [
    {"slug": "freetype", "name": "FreeType", "licence": "FTL",
     "in": [("skrifa", "0.42.1"), ("read-fonts", "0.39.2")],
     "texts": {"FTL.TXT": (
         "https://gitlab.freedesktop.org/freetype/freetype/-/raw/"
         "42608f77f20749dd6ddc9e0536788eaad70ea4b5/docs/FTL.TXT",
         "08c135755dd589039470f1fdbb400daaabaaa50d0b366d19cebff4d22986baa1")},
     # The FTL's credit sentence, for the year of the FreeType sources pinned (1996-2024).
     "holds": ["Portions of this software are copyright © 2024 The FreeType Project "
               "(www.freetype.org). All rights reserved."]},
    {"slug": "resvg", "name": "resvg", "licence": "MPL-2.0", "in": [("krilla", KRILLA_VERSION)],
     "texts": {"LICENSE.txt": (
         _GH + "linebender/resvg/ebb3984ef00afd9dc0b493a38f5b163baa41c4d5/LICENSE.txt",
         "fab3dd6bdab226f1c08630b1dd917e11fcb4ec5e1e020e2c16f83a0a13863e85")},
     # The covered file, as compiled: shipped as licenses/resvg-krilla-content.rs, taken from the
     # tree that was built and checked byte for byte against it (spec 0003 §11).
     "tree": {"krilla-content.rs": "vendor/krilla/src/content.rs"},
     "holds": ["content_draw_path", "resvg-krilla-content.rs"]},
    {"slug": "vello", "name": "vello", "licence": "Apache-2.0 OR MIT",
     "in": [("krilla", KRILLA_VERSION)],
     "texts": {"LICENSE-MIT": (
         _GH + "linebender/vello/628e75b681b5b5710432fe6b474c252807ec7c19/LICENSE-MIT",
         "adf157330f722fe7cfd5964a2a6974eff851b718228c6735724a11706e6f4dec")}},
    {"slug": "ttf-parser", "name": "ttf-parser", "licence": "MIT OR Apache-2.0",
     "in": [("read-fonts", "0.39.2")],
     "texts": {"LICENSE-MIT": (
         _GH + "harfbuzz/ttf-parser/56c33b910b03ca152f78363ec471c5dfd97c3069/LICENSE-MIT",
         "f3c9fe731c701ed77fd5fbaac573872af04dc5869385eb9bd5e3c73c42713814")}},
    {"slug": "fonttools", "name": "fonttools", "licence": "MIT",
     "in": [("write-fonts", "0.48.1"), ("kurbo", "0.13.1")],
     "texts": {"LICENSE": (
         _GH + "fonttools/fonttools/3b9a73ff8379ab49d3ce35aaaaf04b3a7d9d1655/LICENSE",
         "6787208f83f659ccbc2223b2fde952ffa6f7e8aca62f1a8a2bf5bc51bb1b2383")}},
    {"slug": "harfbuzz", "name": "HarfBuzz", "licence": "MIT-Modern-Variant",
     "in": [("write-fonts", "0.48.1")],
     "texts": {"COPYING": (
         _GH + "harfbuzz/harfbuzz/5d543d64222c6ce45332d0c188790f90691ef112/COPYING",
         "ba8f810f2455c2f08e2d56bb49b72f37fcf68f1f4fade38977cfd7372050ad64")}},
    {"slug": "rust-font-tools", "name": "rust-font-tools", "licence": "Apache-2.0",
     "in": [("write-fonts", "0.48.1")],
     "texts": {"LICENSE": (
         _GH + "simoncozens/rust-font-tools/105436d3a617ddbebd25f790b041ff506bd90d44/LICENSE",
         "c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4")}},
    {"slug": "stackoverflow-55292215", "name": "Stack Overflow answer 55292215",
     "licence": "CC-BY-SA-4.0", "in": [("write-fonts", "0.48.1")],
     "texts": {"legalcode.txt": (
         _GH + "creativecommons/cc-legal-tools-data/826555da0ca72638982991429a9c2a48de3ddb65/"
         "docs/licenses/by-sa/4.0/legalcode.txt",
         "28a9529c7d0bb4dc51f4bf5c116a3d16ef247a052f7591466768ddf563fd1cf5")},
     "holds": ["Shepmaster"]},
    {"slug": "wide", "name": "wide", "licence": "Zlib", "in": [("tiny-skia", "0.12.0")],
     "texts": {"LICENSE-ZLIB.txt": (
         _GH + "Lokathor/wide/af1f0e869cbd7873695a5ce91ad4f136c412c108/LICENSE-ZLIB.txt",
         "3c6921f3dfec0bed0cfa2d632616edd7380a875c8ad76c7b23dc59892259f62c")}},
    {"slug": "lyon", "name": "lyon", "licence": "MIT OR Apache-2.0", "in": [("kurbo", "0.13.1")],
     "texts": {"LICENSE-MIT": (
         _GH + "nical/lyon/542cadfad62604d9a46bbb726f496df751bf7e88/LICENSE-MIT",
         "80f275e90d799911ed3830a7f242a2ef5a4ade2092fe0aa07bfb2d2cf2f2b95e")}},
    {"slug": "abseil", "name": "Abseil SwissTable", "licence": "Apache-2.0",
     # 0.17.1 is the copy inside Rust's standard library (a vendored sysroot crate).
     "in": [("hashbrown", "0.17.2"), ("hashbrown", "0.17.1")],
     "texts": {"LICENSE": (
         _GH + "abseil/abseil-cpp/2065f4ded0558c6f89fee67c8e5228feb4eb960e/LICENSE",
         "c79a7fea0e3cac04cd43f20e7b648e5a0ff8fa5344e644b0ee09ca1162b62747")},
     "holds": ["Copyright 2018 The Abseil Authors"]},
    {"slug": "ryu-c", "name": "Ryu (C)", "licence": "Apache-2.0 OR BSL-1.0",
     "in": [("ryu", "1.0.23")],
     "texts": {
         "LICENSE-Apache2": (
             _GH + "ulfjack/ryu/72e18e8d14d4392a4a3261f37cde248e4fbedbec/LICENSE-Apache2",
             "c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4"),
         "LICENSE-Boost": (
             _GH + "ulfjack/ryu/72e18e8d14d4392a4a3261f37cde248e4fbedbec/LICENSE-Boost",
             "c9bff75738922193e67fa726fa225535870d2aa1059f91452c411736284ad566")},
     "holds": ["Copyright 2018 Ulf Adams"]},
]

# macOS: the only libraries the binary may load, each from the system, never shipped. The name
# given to the linker -> the install name its stub (.tbd) names.
MACOS_DYLIBS = {
    "System": "/usr/lib/libSystem.B.dylib",
    "iconv": "/usr/lib/libiconv.2.dylib",
    "charset": "/usr/lib/libcharset.1.dylib",
}

# Recognisable text per SPDX identifier: every phrase in `need` must appear and none in `not`
# (whitespace and case ignored). Phrases are taken from the licence's own wording, chosen so that one
# licence's text does not pass for another's: MIT's grant is worded apart from BSL-1.0's and
# Unicode-3.0's, 0BSD's ends where ISC's goes on to ask for the notice, and the AGPL is named by its
# own title and date (GPL-3.0's text names the AGPL in its section 13).
LICENCE_PHRASES = {
    "MIT": {
        "need": ["permission is hereby granted, free of charge, to any person obtaining a copy of "
                 "this software and associated documentation files",
                 # two halves: the standard text has "(including the next paragraph)" between them
                 # in some crates' files
                 "the above copyright notice and this permission notice",
                 "shall be included in all copies or substantial portions of the software"],
        "not": ["boost software license", "unicode license"],
    },
    "0BSD": {
        "need": ["permission to use, copy, modify, and/or distribute this software for any purpose"
                 " with or without fee is hereby granted. the software is provided"],
        "not": ["provided that the above copyright notice"],
    },
    "Apache-2.0": {
        "need": ["apache license", "version 2.0", "terms and conditions for use, reproduction"],
    },
    "NCSA": {"need": ["university of illinois/ncsa open source license"]},
    "Zlib": {
        "need": ["this software is provided 'as-is'",
                 "altered source versions must be plainly marked"],
    },
    "BSD-2-Clause": {
        "need": ["redistribution and use in source and binary forms"],
        "not": ["may be used to endorse or promote products"],
    },
    "BSD-3-Clause": {
        "need": ["redistribution and use in source and binary forms",
                 "may be used to endorse or promote products"],
    },
    "BSL-1.0": {"need": ["boost software license - version 1.0"]},
    "Unlicense": {
        "need": ["this is free and unencumbered software released into the public domain"],
    },
    "Unicode-3.0": {"need": ["unicode license v3"]},
    "OFL-1.1": {"need": ["sil open font license", "version 1.1"]},
    "CC0-1.0": {"need": ["cc0 1.0 universal"]},
    "AGPL-3.0-or-later": {
        "need": ["gnu affero general public license version 3, 19 november 2007",
                 "remote network interaction"],
    },
    "FTL": {"need": ["the freetype project license",
                     "portions of this software are copyright"]},
    "MPL-2.0": {"need": ["mozilla public license version 2.0",
                         "exhibit a - source code form license notice"]},
    # HarfBuzz's "Old MIT": not MIT's grant (MIT's phrases do not match it, nor its MIT's).
    "MIT-Modern-Variant": {
        "need": ["permission is hereby granted, without written agreement and without license or "
                 "royalty fees, to use, copy, modify, and distribute this software and its "
                 "documentation for any purpose, provided that the above copyright notice and the "
                 "following two paragraphs appear in all copies of this software"],
    },
    "CC-BY-SA-4.0": {"need": ["attribution-sharealike 4.0 international public license"]},
    PRIVATE_LICENCE: {"need": ["mdi-convert. all rights reserved. no licence to this software is "
                               "granted."]},
}
# Licence exceptions: legal only after WITH, and every one of them only after a licence it is written
# for.
EXCEPTION_PHRASES = {
    "LLVM-exception": {"need": ["llvm exceptions to the apache 2.0 license"], "for": {"Apache-2.0"}},
}
LICENCE_FILE = re.compile(r"^(LICEN[CS]E|COPYING|COPYRIGHT|NOTICE|UNLICENSE)", re.IGNORECASE)
# What the source archive is checked against: everything the build reads, and the tooling that made
# the build and this record (scripts/, .devcontainer/), so the record proves it was made by the
# commit's own scripts. The root licence files (LICENCE_FILE) are checked as well.
BUILT_PATHS = ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "src/", "vendor/", "scripts/",
               ".devcontainer/")
# LICENSES/ holds the private text, which exists only while Cargo.toml has no `license` (spec 0003
# §9): checked against the archive when it is in the tree, and not required when it is not.
OPTIONAL_PATHS = ("LICENSES/",)


class RecordError(Exception):
    pass


def fail(msg):
    raise RecordError(msg)


def run(*args, env=None, **kw):
    return subprocess.run(args, check=True, capture_output=True, text=True, env=env, **kw).stdout


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


# ---------------------------------------------------------------------------------------------
# Licence expressions


def normalise_licence(expr):
    """crates.io's legacy `/` separator means OR. Mixed with AND, WITH or parentheses its grouping
    is not defined, so that is refused."""
    expr = expr.strip()
    if "/" in expr:
        if re.search(r"\b(AND|WITH)\b|[()]", expr):
            fail(f"licence {expr!r} mixes the legacy `/` with AND, WITH or parentheses: its "
                 "grouping is not defined")
        expr = re.sub(r"\s*/\s*", " OR ", expr)
    return expr


def licence_covered(expr, texts):
    """True if `texts` (normalised file contents) cover the SPDX expression `expr`."""
    tokens = re.findall(r"\(|\)|[A-Za-z0-9.+-]+", expr)
    pos = 0

    def matches(rule, t):
        return all(p in t for p in rule["need"]) and not any(p in t for p in rule.get("not", ()))

    def has(ident):
        if ident in EXCEPTION_PHRASES:
            fail(f"{ident!r} (in {expr!r}) is a licence exception: it is legal only after WITH")
        if ident not in LICENCE_PHRASES:
            fail(f"licence identifier {ident!r} (in {expr!r}) is not one the build recognises")
        return any(matches(LICENCE_PHRASES[ident], t) for t in texts)

    def has_exception(ident, licence):
        rule = EXCEPTION_PHRASES.get(ident)
        if rule is None:
            fail(f"{ident!r} (in {expr!r}) follows WITH but is not a licence exception the build "
                 "recognises")
        if licence not in rule["for"]:
            fail(f"{ident!r} (in {expr!r}) is not an exception to {licence}")
        return any(matches(rule, t) for t in texts)

    def peek():
        return tokens[pos] if pos < len(tokens) else None

    def take():
        nonlocal pos
        if pos >= len(tokens):
            fail(f"cannot parse licence expression {expr!r}")
        pos += 1
        return tokens[pos - 1]

    def atom():
        if peek() == "(":
            take()
            v = disj()
            if take() != ")":
                fail(f"unbalanced licence expression {expr!r}")
            return v
        ident = take()
        if ident in ("(", ")", "AND", "OR", "WITH"):
            fail(f"cannot parse licence expression {expr!r}")
        v = has(ident)
        if peek() == "WITH":
            take()
            v = has_exception(take(), ident) and v
        return v

    def conj():
        v = atom()
        while peek() == "AND":
            take()
            v = atom() and v
        return v

    def disj():
        v = conj()
        while peek() == "OR":
            take()
            v = conj() or v
        return v

    result = disj()
    if pos != len(tokens):
        fail(f"cannot parse licence expression {expr!r}")
    return result


def normalised_text(path):
    return " ".join(path.read_text(errors="replace").split()).lower()


def self_test():
    """The licence-text check on crafted cases (`licence-record.py --self-test`, in the image: it
    needs Python 3.11). The texts are the opening wording of each licence, enough for its phrases;
    MIT and Apache-2.0 are krilla's upstream files."""
    global REPO, NOTICES

    def norm(text):
        return " ".join(text.split()).lower()

    lic = REPO / "vendor/krilla-licence"
    mit = norm((lic / "LICENSE_MIT").read_text())
    apache = norm((lic / "LICENSE_APACHE").read_text())
    bsl = norm("""Boost Software License - Version 1.0 - August 17th, 2003
        Permission is hereby granted, free of charge, to any person or organization obtaining a
        copy of the software and accompanying documentation covered by this license (the
        "Software") to use, reproduce, display, distribute, execute, and transmit the Software""")
    unicode = norm("""UNICODE LICENSE V3
        Permission is hereby granted, free of charge, to any person obtaining a copy of data files
        and any associated documentation (the "Data Files") or software and any associated
        documentation (the "Software") to deal in the Data Files or Software without restriction,
        ... provided that either (a) this copyright and permission notice appear with all copies
        of the Data Files or Software, or (b) this copyright and permission notice appear in
        associated Documentation. ... the above copyright notice and this permission notice shall
        be included in all copies or substantial portions of the software""")
    isc = norm("""ISC License
        Permission to use, copy, modify, and/or distribute this software for any purpose with or
        without fee is hereby granted, provided that the above copyright notice and this
        permission notice appear in all copies.
        THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES""")
    obsd = norm("""Permission to use, copy, modify, and/or distribute this software for any purpose
        with or without fee is hereby granted.
        THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES""")
    gpl3 = norm("""GNU GENERAL PUBLIC LICENSE Version 3, 29 June 2007 ...
        13. Use with the GNU Affero General Public License. Notwithstanding any other provision of
        this License, you have permission to link or combine any covered work with a work licensed
        under version 3 of the GNU Affero General Public License""")
    agpl = norm("""GNU AFFERO GENERAL PUBLIC LICENSE Version 3, 19 November 2007 ...
        13. Remote Network Interaction; Use with the GNU General Public License.""")
    llvm = norm("""---- LLVM Exceptions to the Apache 2.0 License ----
        As an exception, if, as a result of your compiling your source code""")
    bytemuck = norm("""MIT License
        Permission is hereby granted, free of charge, to any person obtaining a copy of this
        software and associated documentation files (the "Software"), to deal in the Software
        without restriction, ... The above copyright notice and this permission notice (including
        the next paragraph) shall be included in all copies or substantial portions of the
        Software.""")
    private = norm(PRIVATE_LICENCE_TEXT.decode())
    cases = [
        # (expression, texts, expected: True / False / "refused")
        ("MIT", [mit], True),
        ("MIT", [bytemuck], True),
        ("MIT OR Zlib", [bytemuck], True),
        ("MIT", [bsl], False),
        ("MIT", [unicode], False),
        ("BSL-1.0", [bsl], True),
        ("Unicode-3.0", [unicode], True),
        ("0BSD", [obsd], True),
        ("0BSD", [isc], False),
        ("AGPL-3.0-or-later", [agpl], True),
        ("AGPL-3.0-or-later", [gpl3], False),
        ("Apache-2.0 WITH LLVM-exception", [apache, llvm], True),
        ("Apache-2.0 WITH LLVM-exception", [apache], False),
        ("MIT WITH Apache-2.0", [mit, apache], "refused"),
        ("MIT WITH LLVM-exception", [mit, llvm], "refused"),
        ("LLVM-exception", [llvm], "refused"),
        ("MIT OR LLVM-exception", [mit, llvm], "refused"),
        ("MIT OR Apache-2.0", [apache], True),
        ("MIT AND Apache-2.0", [apache], False),
        ("(MIT", [mit], "refused"),
        ("MIT AND", [mit], "refused"),
        ("mit", [mit], "refused"),
        ("", [], "refused"),
        (PRIVATE_LICENCE, [private], True),
        (PRIVATE_LICENCE, [mit], False),
        ("MIT", [private], False),
        (PRIVATE_LICENCE, [norm("mdi-convert. All rights reserved.")], False),
    ]
    failed = 0
    for expr, texts, want in cases:
        try:
            have = licence_covered(expr, texts)
        except RecordError:
            have = "refused"
        if have != want:
            failed += 1
            print(f"self-test: {expr!r}: expected {want}, got {have}")
    for raw, want in [("MIT/Apache-2.0", "MIT OR Apache-2.0"), ("MIT / Apache-2.0 AND Zlib", None),
                      ("(MIT/Zlib)", None)]:
        try:
            have = normalise_licence(raw)
        except RecordError:
            have = None
        if have != want:
            failed += 1
            print(f"self-test: normalise {raw!r}: expected {want!r}, got {have!r}")
    shipped = 'static D: &[u8] = include_bytes!("../data.bin");\n'
    for label, src, want in [
        ("shipped data after a test module",
         '#[cfg(test)]\nmod helpers {\n    const S: &str = "}{";\n    fn f() { let _ = \'}\'; }\n}\n' + shipped,
         shipped),
        ("test data in a test module only",
         '#[cfg(test)]\n#[allow(\n    dead_code,\n    unused\n)] // a test\nmod tests {\n'
         '    static T: &[u8] = include_bytes!("x.bin");\n}\n', ""),
        ("test module that does not close", '#[cfg(test)]\nmod t {\n fn f() {\n', "refused"),
    ]:
        try:
            have = strip_test_modules(src, label).strip()
        except RecordError:
            have = "refused"
        if have != want.strip():
            failed += 1
            print(f"self-test: {label}: expected {want!r}, got {have!r}")
    # ORIGINS (spec 0003 §7, §11): every pinned text is the file pinned, every NOTICE names its
    # crates, every origin's licence is met by its texts; and the new identifiers are not met by
    # one another's texts or by MIT's and Apache-2.0's.
    origin_texts = {}
    for origin in ORIGINS:
        try:
            texts = [norm(f.read_text()) for f in origin_files(origin)]
            have = licence_covered(origin["licence"], texts)
        except RecordError as e:
            have = f"refused ({e})"
        origin_texts[origin["slug"]] = texts if have is True else []
        if have is not True:
            failed += 1
            print(f"self-test: origin {origin['slug']}: expected its texts to cover "
                  f"{origin['licence']}, got {have}")
    ot = origin_texts
    cross = [
        ("MIT", ot["harfbuzz"], False),
        ("MIT-Modern-Variant", ot["fonttools"], False),
        ("MIT-Modern-Variant", [mit], False),
        ("MPL-2.0", [apache], False),
        ("Apache-2.0", ot["resvg"], False),
        ("FTL", [mit, apache], False),
        ("CC-BY-SA-4.0", [mit, apache], False),
        ("MIT", ot["stackoverflow-55292215"], False),
        ("Zlib", ot["wide"], True),
        ("BSL-1.0", ot["ryu-c"], True),
    ]
    for expr, texts, want in cross:
        have = licence_covered(expr, texts)
        if have != want:
            failed += 1
            print(f"self-test: {expr!r} on another licence's text: expected {want}, got {have}")
    # mdi-convert's own licence (spec 0003 §9), in a scratch repo root holding what each case says,
    # with the test variables set as given. A case: label, Cargo.toml's license, files in the root
    # (name -> bytes), variables, expected (expression, test build, private) or "refused".
    mit_text = (lic / "LICENSE_MIT").read_bytes()
    priv = PRIVATE_LICENCE_TEXT
    standin = {"MDI_LICENSE_FOR_TEST": "MIT", "MDI_LICENSE_FILE_FOR_TEST": "LICENSE-FOR-TEST"}
    own_cases = [
        ("no license, no stand-in: private", None, {PRIVATE_LICENCE_FILE: priv, "src/a": b""},
         {}, (PRIVATE_LICENCE, False, True)),
        ("private text missing", None, {}, {}, "refused"),
        ("private text altered", None, {PRIVATE_LICENCE_FILE: priv + b"x"}, {}, "refused"),
        ("private text not UTF-8", None, {PRIVATE_LICENCE_FILE: b"\xff\xfe"}, {}, "refused"),
        ("license set but no root file", "MIT", {}, {}, "refused"),
        ("license set, root file, no LICENSES/", "MIT", {"LICENSE": mit_text}, {},
         ("MIT", False, False)),
        ("license set, private text still there", "MIT",
         {"LICENSE": mit_text, PRIVATE_LICENCE_FILE: priv}, {}, "refused"),
        ("stand-in", None, {"LICENSE-FOR-TEST": mit_text}, standin, ("MIT", True, False)),
        ("stand-in text without its expression", None, {"LICENSE-FOR-TEST": mit_text},
         {"MDI_LICENSE_FILE_FOR_TEST": "LICENSE-FOR-TEST"}, "refused"),
    ]
    saved = {k: os.environ.pop(k, None) for k in ("MDI_LICENSE_FOR_TEST", "MDI_LICENSE_FILE_FOR_TEST")}
    real_repo = REPO
    try:
        for label, declared, files, env, want in own_cases:
            with tempfile.TemporaryDirectory() as tmp:
                for rel, data in files.items():
                    f = Path(tmp) / rel
                    f.parent.mkdir(parents=True, exist_ok=True)
                    f.write_bytes(data)
                REPO = Path(tmp)
                os.environ.update(env)
                try:
                    expr, _, test, private_build = own_licence({"licence": declared})
                    have = (expr, test, private_build)
                except RecordError:
                    have = "refused"
                for k in env:
                    del os.environ[k]
                REPO = real_repo
            if have != want:
                failed += 1
                print(f"self-test: own licence, {label}: expected {want!r}, got {have!r}")
    finally:
        REPO = real_repo
        os.environ.update({k: v for k, v in saved.items() if v is not None})
    # A malformed NOTICE is a refusal with a message, not a traceback.
    with tempfile.TemporaryDirectory() as tmp:
        real_notices = NOTICES
        probe = {"slug": "probe", "texts": {}, "in": []}
        d = Path(tmp) / "probe"
        d.mkdir()
        (d / "NOTICE").write_bytes(b"ok \xff\xfe")
        REPO = Path(tmp).parent
        NOTICES = Path(tmp).name
        try:
            origin_files(probe)
            have = "accepted"
        except RecordError:
            have = "refused"
        finally:
            REPO, NOTICES = real_repo, real_notices
        if have != "refused":
            failed += 1
            print(f"self-test: a NOTICE that is not UTF-8: expected refused, got {have}")
    notice_cases = 1
    total = len(cases) + 3 + 3 + len(ORIGINS) + len(cross) + len(own_cases) + notice_cases
    print(f"self-test: {total - failed} of {total} cases as expected")
    return failed == 0


# ---------------------------------------------------------------------------------------------
# ELF / Mach-O / ar helpers (pure Python: zig's ar member names are full paths, so `ar x` by name
# fails, and the image has no Mach-O tools)


def ar_members(path):
    data = Path(path).read_bytes()
    if not data.startswith(b"!<arch>\n"):
        fail(f"{path} is not an ar archive")
    pos, longnames = 8, b""
    while pos + 60 <= len(data):
        header = data[pos : pos + 60]
        name = header[:16].decode().rstrip()
        size = int(header[48:58].decode().strip())
        body = data[pos + 60 : pos + 60 + size]
        pos += 60 + size + (size & 1)
        if name == "//":
            longnames = body
            continue
        if name in ("/", "/SYM64/"):
            continue
        if name.startswith("/") and name[1:].isdigit():
            off = int(name[1:])
            name = longnames[off : longnames.index(b"\n", off)].decode()
        yield name.rstrip("/"), body


def elf_symbol_string(obj, symbol):
    """The NUL-terminated string a defined symbol points at, in a relocatable ELF64 LE object."""
    if obj[:4] != b"\x7fELF" or obj[4] != 2 or obj[5] != 1:
        fail("expected a 64-bit little-endian ELF object")
    shoff, = struct.unpack_from("<Q", obj, 0x28)
    shentsize, shnum = struct.unpack_from("<HH", obj, 0x3A)
    sections = [struct.unpack_from("<IIQQQQIIQQ", obj, shoff + i * shentsize) for i in range(shnum)]
    for sh in sections:
        if sh[1] != 2:  # SHT_SYMTAB
            continue
        strtab = sections[sh[6]]
        for off in range(sh[4], sh[4] + sh[5], sh[9]):
            st_name, _, _, st_shndx, st_value, _ = struct.unpack_from("<IBBHQQ", obj, off)
            name_at = strtab[4] + st_name
            name = obj[name_at : obj.index(b"\0", name_at)].decode()
            if name == symbol and 0 < st_shndx < shnum:
                at = sections[st_shndx][4] + st_value
                return obj[at : obj.index(b"\0", at)].decode()
    fail(f"symbol {symbol} not found")


LC_LOAD_DYLIB, LC_LOAD_WEAK_DYLIB, LC_REEXPORT_DYLIB = 0xC, 0x80000018, 0x8000001F
LC_LAZY_LOAD_DYLIB, LC_LOAD_UPWARD_DYLIB, LC_RPATH = 0x20, 0x80000023, 0x8000001C
LC_LOAD_DYLINKER = 0xE


def macho_dylibs(path):
    """The libraries a 64-bit arm64 Mach-O executable loads, and any rpath it carries."""
    d = Path(path).read_bytes()
    if len(d) < 32:
        fail(f"{path} is not a Mach-O file")
    magic, cputype, _, filetype, ncmds, sizeofcmds = struct.unpack_from("<IiiIII", d, 0)
    if magic != 0xFEEDFACF or cputype != 0x0100000C or filetype != 2:
        fail(f"{path} is not a 64-bit arm64 Mach-O executable")
    if 32 + sizeofcmds > len(d):
        fail(f"{path}: load commands run past the file")
    dylibs, rpaths, off = [], [], 32
    for _ in range(ncmds):
        cmd, size = struct.unpack_from("<II", d, off)
        if size < 8 or off + size > 32 + sizeofcmds:
            fail(f"{path}: a load command has a bad size")
        if cmd in (LC_LOAD_DYLIB, LC_LOAD_WEAK_DYLIB, LC_REEXPORT_DYLIB, LC_LAZY_LOAD_DYLIB,
                   LC_LOAD_UPWARD_DYLIB, LC_RPATH):
            name_off, = struct.unpack_from("<I", d, off + 8)
            if not 12 <= name_off < size:
                fail(f"{path}: a load command's name lies outside it")
            name = d[off + name_off : off + size].split(b"\0")[0].decode()
            if cmd == LC_RPATH:
                rpaths.append(name)
            else:
                dylibs.append((cmd, name))
        off += size
    return dylibs, rpaths


def tbd_install_name(path):
    text = Path(path).read_text(errors="replace")
    if not text.startswith("--- !tapi-tbd"):
        fail(f"{path} is not a text stub (.tbd)")
    m = re.search(r"^install-name:\s*'?([^'\s]+)'?\s*$", text, re.M)
    if not m:
        fail(f"{path} names no install-name")
    return m.group(1)


# ---------------------------------------------------------------------------------------------
# Toolchain


def pins():
    toolchain = tomllib.loads((REPO / "rust-toolchain.toml").read_text())["toolchain"]["channel"]
    dockerfile = (REPO / ".devcontainer/Dockerfile").read_text() \
        if (REPO / ".devcontainer/Dockerfile").exists() else None
    if dockerfile is None:
        fail(".devcontainer/Dockerfile is not in the build tree: the zig pin cannot be read")
    zig = re.search(r"^ARG ZIG_VERSION=(\S+)", dockerfile, re.M)
    zigbuild = re.search(r"cargo-zigbuild@(\S+)", dockerfile)
    if not zig or not zigbuild:
        fail(".devcontainer/Dockerfile does not name the zig and cargo-zigbuild pins")
    return toolchain, zig.group(1), zigbuild.group(1)


def toolchain_info():
    rust_pin, zig_pin, zigbuild_pin = pins()
    rustc = run("rustc", "-vV")
    rustc_version = re.search(r"^release: (\S+)", rustc, re.M).group(1)
    host = re.search(r"^host: (\S+)", rustc, re.M).group(1)
    zig_version = run("zig", "version").strip()
    zigbuild_version = run("cargo-zigbuild", "--version").split()[-1]
    clang = run("zig", "cc", "--version").splitlines()[0]
    checks = [
        ("rustc", rustc_version, rust_pin),
        ("zig", zig_version, zig_pin),
        ("cargo-zigbuild", zigbuild_version, zigbuild_pin),
    ]
    for name, have, want in checks:
        if have != want:
            fail(f"{name} is {have}, but the pin is {want}")
    cargo = run("cargo", "--version").strip()
    # cargo ships with rustc: the same release number is its pin.
    if cargo.split()[:2] != ["cargo", rust_pin]:
        fail(f"cargo is {cargo!r}, but the pin is {rust_pin} (rustc's)")
    if rust_pin not in RUST_SOURCES:
        fail(f"no Rust source URL recorded for rustc {rust_pin}: extend RUST_SOURCES")
    if zig_pin not in ZIG_BUNDLED:
        fail(f"zig {zig_pin}'s bundled musl/libunwind are not recorded: extend ZIG_BUNDLED")
    if f"clang version {ZIG_BUNDLED[zig_pin]['clang']}" not in clang:
        fail(f"zig cc reports {clang!r}, expected clang {ZIG_BUNDLED[zig_pin]['clang']}")
    sysroot = Path(run("rustc", "--print", "sysroot").strip())
    return {
        "rustc": rustc.splitlines()[0],
        "rustc_version": rustc_version,
        "cargo": cargo,
        "zig": zig_version,
        "zig_cc": clang,
        "zigbuild": zigbuild_version,
        "sysroot": sysroot,
        "objcopy": sysroot / "lib/rustlib" / host / "bin/rust-objcopy",
        "library": sysroot / "lib/rustlib/src/rust/library",
        "zig_lib": Path(json.loads(run("zig", "env"))["lib_dir"]),
    }


# ---------------------------------------------------------------------------------------------
# Crates


def app_crates(triple):
    """Packages that ship for `triple`: cargo tree over normal edges, proc-macros excluded."""
    tree = run(
        "cargo", "tree", "--locked", "-e", "normal,no-proc-macro", "--target", triple,
        "--prefix", "none", "--format", "{p}", cwd=REPO,
    )
    shipped = set()
    for line in tree.splitlines():
        m = re.match(r"^(\S+) v(\S+)", line)
        if m:
            shipped.add((m.group(1), m.group(2)))
    meta = json.loads(run(
        "cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", triple,
        cwd=REPO,
    ))
    lock = {
        (p["name"], p["version"]): p.get("checksum")
        for p in tomllib.loads((REPO / "Cargo.lock").read_text())["package"]
    }
    # Keyed by (name, version): the graph may hold two versions of one crate.
    crates, lib_names = {}, {}
    for p in meta["packages"]:
        key = (p["name"], p["version"])
        if key not in shipped:
            continue
        for t in p["targets"]:
            if "lib" in t["kind"] or "rlib" in t["kind"]:
                lib_names.setdefault(t["name"].replace("-", "_"), set()).add(p["name"])
        crates[key] = {
            "name": p["name"],
            "version": p["version"],
            "licence": p["license"] and normalise_licence(p["license"]),
            "dir": Path(p["manifest_path"]).parent,
            "checksum": lock.get(key),
            "local": p["source"] is None,
        }
    if len(crates) != len(shipped):
        fail(f"cargo tree and cargo metadata disagree for {triple}")
    return crates, lib_names


def sysroot_crates(library):
    """name -> crate info for everything in the toolchain's library workspace."""
    lock = tomllib.loads((library / "Cargo.lock").read_text())["package"]
    in_tree = {}
    for manifest in library.glob("**/Cargo.toml"):
        if "vendor" in manifest.relative_to(library).parts:
            continue
        pkg = tomllib.loads(manifest.read_text()).get("package", {})
        lic = pkg.get("license")
        if "name" in pkg and isinstance(lic, str):
            in_tree.setdefault(pkg["name"], []).append((manifest.parent, normalise_licence(lic)))
    crates = {}
    for p in lock:
        name, version = p["name"], p["version"]
        info = {"name": name, "version": version, "checksum": p.get("checksum")}
        if p.get("source"):
            vendored = library / "vendor" / f"{name}-{version}"
            if not vendored.is_dir():
                continue
            pkg = tomllib.loads((vendored / "Cargo.toml").read_text())["package"]
            recorded = json.loads((vendored / ".cargo-checksum.json").read_text())["package"]
            if recorded != p["checksum"]:
                fail(f"vendored {name} {version} checksum {recorded} != lockfile {p['checksum']}")
            info.update(dir=vendored, licence=normalise_licence(pkg["license"]), vendored=True)
        else:
            found = in_tree.get(name, [])
            if not found:
                continue
            licences = {lic for _, lic in found}
            if len(licences) != 1:
                fail(f"in-tree crate {name} has conflicting licences {licences}")
            info.update(dir=found[0][0], licence=licences.pop(), vendored=False)
        crates[name.replace("-", "_")] = info
    return crates


def root_licence_files(directory):
    return sorted(
        f for f in directory.iterdir() if f.is_file() and LICENCE_FILE.match(f.name)
    )


def in_tree_licence_files(crate_dir, library):
    """Licence files at the crate root, else the nearest enclosing directory below library/."""
    d = crate_dir
    while d != library and library in d.parents:
        files = root_licence_files(d)
        if files:
            return files
        d = d.parent
    return []


# ---------------------------------------------------------------------------------------------
# Sources this repo ships itself: its own archive, and the patched krilla


def check_source_archive(archive, name):
    """The archive must hold exactly the files the build read (BUILT_PATHS, and the root licence
    files), byte for byte."""
    want = {}
    for rel in BUILT_PATHS + OPTIONAL_PATHS:
        p = REPO / rel
        if not p.exists():
            if rel in OPTIONAL_PATHS:
                continue
            fail(f"{rel} is not in the build tree")
        files = [p] if p.is_file() else sorted(
            f for f in p.rglob("*")
            if f.is_file() and f.name != ".DS_Store" and "__pycache__" not in f.parts
        )
        for f in files:
            want[f.relative_to(REPO).as_posix()] = f.read_bytes()
    for f in root_licence_files(REPO):
        want[f.name] = f.read_bytes()
    have = {}
    with tarfile.open(archive, "r:gz") as tar:
        for m in tar.getmembers():
            if m.isdir() and m.name.rstrip("/") == name:
                continue
            if not m.name.startswith(f"{name}/"):
                fail(f"{archive.name}: member {m.name} is outside {name}/")
            rel = m.name[len(name) + 1 :]
            root_licence = "/" not in rel and LICENCE_FILE.match(rel)
            if m.isfile() and (rel.startswith(BUILT_PATHS + OPTIONAL_PATHS) or root_licence):
                have[rel] = tar.extractfile(m).read()
    if have.keys() != want.keys():
        extra = sorted(have.keys() - want.keys())[:5]
        missing = sorted(want.keys() - have.keys())[:5]
        fail(f"{archive.name} is not the tree that was built (only in archive {extra}, "
             f"only in tree {missing})")
    for rel in want:
        if have[rel] != want[rel]:
            fail(f"{archive.name}: {rel} differs from the tree that was built")


def deterministic_tar_gz(dest, entries):
    """entries: (path in archive, bytes, executable). Same input -> same bytes (no dates)."""
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode="w", format=tarfile.USTAR_FORMAT) as tar:
        dirs = set()
        for path, _, _ in entries:
            parts = path.split("/")[:-1]
            for i in range(1, len(parts) + 1):
                dirs.add("/".join(parts[:i]))
        items = [(d + "/", None, True) for d in dirs] + list(entries)
        for path, data, exe in sorted(items, key=lambda e: e[0]):
            info = tarfile.TarInfo(path.rstrip("/"))
            info.mtime, info.uid, info.gid, info.uname, info.gname = 0, 0, 0, "", ""
            if data is None:
                info.type, info.mode = tarfile.DIRTYPE, 0o755
                tar.addfile(info)
            else:
                info.size, info.mode = len(data), 0o755 if exe else 0o644
                tar.addfile(info, io.BytesIO(data))
    with open(dest, "wb") as f:
        with gzip.GzipFile(filename="", fileobj=f, mode="wb", compresslevel=9, mtime=0) as gz:
            gz.write(raw.getvalue())


def krilla_licence_files():
    files = []
    for name, want in KRILLA_LICENCE_FILES.items():
        f = REPO / "vendor/krilla-licence" / name
        if not f.is_file() or sha256(f) != want:
            fail(f"vendor/krilla-licence/{name} is missing or is not the file at "
                 f"{KRILLA_REPO_FILES}{name}")
        files.append(f)
    return files


def origin_files(origin):
    """The texts of one ORIGINS entry: its pinned upstream files and its NOTICE, and nothing else in
    its directory. The NOTICE must name every crate and version the origin is read in, and hold the
    entry's `holds` sentences."""
    d = REPO / NOTICES / origin["slug"]
    files = []
    for name, (url, want) in origin["texts"].items():
        f = d / name
        if not f.is_file() or sha256(f) != want:
            fail(f"{NOTICES}/{origin['slug']}/{name} is missing or is not the file at {url}")
        files.append(f)
    notice = d / "NOTICE"
    if not notice.is_file():
        fail(f"{NOTICES}/{origin['slug']}/NOTICE is missing")
    try:
        text = notice.read_bytes().decode("utf-8")
    except (UnicodeDecodeError, OSError) as e:
        fail(f"{NOTICES}/{origin['slug']}/NOTICE cannot be read as UTF-8 text ({e})")
    for crate, version in origin["in"]:
        if f"{crate} {version}" not in text:
            fail(f"{NOTICES}/{origin['slug']}/NOTICE does not name {crate} {version}")
    for sentence in origin.get("holds", ()):
        if sentence not in text:
            fail(f"{NOTICES}/{origin['slug']}/NOTICE does not hold {sentence!r}")
    extra = sorted(f.name for f in d.iterdir()
                   if f.name not in origin["texts"] and f.name not in ("NOTICE", ".DS_Store"))
    if extra:
        fail(f"{NOTICES}/{origin['slug']}/ holds {extra}, which nothing pins")
    return [notice] + files


def make_krilla_archive(dest):
    """The patched krilla as built, the patch, and upstream's licence files."""
    top = f"krilla-{KRILLA_VERSION}-patched"
    src = REPO / "vendor/krilla"
    entries = [
        (f"{top}/{f.relative_to(src).as_posix()}", f.read_bytes(), os.access(f, os.X_OK))
        for f in sorted(src.rglob("*")) if f.is_file()
    ]
    entries.append((f"{top}/{Path(KRILLA_PATCH).name}", (REPO / KRILLA_PATCH).read_bytes(), False))
    entries += [(f"{top}/upstream/{f.name}", f.read_bytes(), False) for f in krilla_licence_files()]
    deterministic_tar_gz(dest, entries)


def liberation_source():
    """Version, URL and SHA-256 of the Liberation archive, as scripts/check-liberation.sh pins them."""
    script = (REPO / "scripts/check-liberation.sh").read_text()
    url = re.search(r"^URL=(\S+)$", script, re.M).group(1)
    sha = re.search(r"^SHA=([0-9a-f]{64})$", script, re.M).group(1)
    version = re.search(r"liberation-fonts-ttf-([0-9.]+)\.tar\.gz$", url).group(1)
    return version, url, sha


def own_licence(own):
    """mdi-convert's licence and its text files (spec 0003 §9), as (expression, files, test build,
    private). Cargo.toml's `license` with the root licence files; else a test stand-in; else private:
    LicenseRef-mdi-convert-private, whose source archive is not shipped."""
    test = os.environ.get("MDI_LICENSE_FOR_TEST")
    text = os.environ.get("MDI_LICENSE_FILE_FOR_TEST", "")
    if own["licence"]:
        if (REPO / PRIVATE_LICENCE_FILE).exists():
            fail(f"Cargo.toml now sets license = {own['licence']!r}: remove {PRIVATE_LICENCE_FILE}, "
                 "whose text says no licence is granted, so that it is not published beside it "
                 "(spec 0003 §9)")
        files = root_licence_files(REPO)
        if not files:
            fail(f"Cargo.toml says license = {own['licence']!r}, but the repo root has no LICENSE "
                 "file to ship with it")
        return own["licence"], files, False, False
    if test:
        path = REPO / text
        if not text or not path.is_file():
            fail("MDI_LICENSE_FOR_TEST is set, but MDI_LICENSE_FILE_FOR_TEST does not name its text "
                 "(a file relative to the repo root)")
        return normalise_licence(test), [path], True, False
    if text:
        fail("MDI_LICENSE_FILE_FOR_TEST is set without MDI_LICENSE_FOR_TEST: set both for a test "
             "build, or neither")
    path = REPO / PRIVATE_LICENCE_FILE
    try:
        held = path.read_bytes()
    except OSError:
        held = None
    if held != PRIVATE_LICENCE_TEXT:
        fail(f"Cargo.toml has no `license`, so mdi-convert is private (spec 0003 §9), but "
             f"{PRIVATE_LICENCE_FILE} is missing or does not hold exactly "
             f"{PRIVATE_LICENCE_TEXT.decode().strip()!r}")
    return PRIVATE_LICENCE, [path], False, True


# ---------------------------------------------------------------------------------------------
# The link


def final_link(log, deps_dir, macos):
    """zig's final link command for the binary, from the build log."""
    if macos:
        pattern = re.compile(r"(?:^|\s)zig ld (.*\s-o (\S+/deps/mdi_convert-[0-9a-f]+)\s.*)$")
    else:
        pattern = re.compile(r"(?:^|\s)ld\.lld (.*\s-o (\S+/deps/mdi_convert-[0-9a-f]+)\s.*)$")
    found = [m for m in map(pattern.search, log.read_text().splitlines()) if m]
    if len(found) != 1:
        fail(f"{log}: expected one final link line, found {len(found)}")
    args = found[0].group(1).split()
    if Path(found[0].group(2)).parent.resolve() != deps_dir.resolve():
        fail(f"{log}: final link writes outside {deps_dir}")
    return args


def replay_with_map(args, binary, work):
    out, map_file = work / "replay", work / "link.map"
    replay = list(args)
    replay[replay.index("-o") + 1] = str(out)
    run("zig", "ld.lld", *replay, f"-Map={map_file}")
    if out.read_bytes() != binary.read_bytes():
        fail(f"replayed link of {binary} is not byte-identical: the map does not describe it")
    return map_file


def map_contributions(map_file):
    """Input file -> bytes of its sections placed in the output (lld map format)."""
    sizes = {}
    row = re.compile(r"^\s*[0-9a-f]+\s+[0-9a-f]+\s+([0-9a-f]+)\s+\d+ {9}(\S.*)$")
    for line in map_file.read_text().splitlines():
        m = row.match(line)
        if not m:
            continue
        source = m.group(2)
        cut = source.rfind(":(")
        source = source[:cut] if cut != -1 else source
        am = re.match(r"^(.*?\.(?:a|rlib))\(.*\)$", source)
        source = am.group(1) if am else source
        sizes[source] = sizes.get(source, 0) + int(m.group(1), 16)
    return sizes


def macos_link_parts(args):
    """Split zig's Mach-O link line into what `zig cc` is given to make it again."""
    inputs, search, libs, crt, i = [], [], [], None, 0
    while i < len(args):
        a = args[i]
        if a == "-platform_version":
            i += 4
            continue
        if a in ("-e", "-o"):
            i += 2
            continue
        if a in ("-dynamic", "-dead_strip"):
            i += 1
            continue
        if a.startswith("-L"):
            search.append(a)
        elif a.startswith("-l"):
            libs.append(a)
        elif a.startswith("-"):
            fail(f"zig's Mach-O link line has an option the replay does not know: {a}")
        elif Path(a).name == "libcompiler_rt.a":
            crt = a
        else:
            inputs.append(a)
        i += 1
    return inputs, search, libs, crt


def replay_macos(args, binary, work, tc, crt):
    """Make the Mach-O link again with `zig cc` and strip it as rustc does (`rust-objcopy
    --strip-all`; the ad hoc signature names the file, so the replay keeps the binary's name).
    The replay must print the same zig link line and give a byte-identical binary. Then once more
    with zig's compiler-rt swapped for an empty archive: byte-identical again proves compiler-rt
    contributed nothing (zig's Mach-O linker writes no map)."""
    inputs, search, libs, _ = macos_link_parts(args)
    shipped_out = args[args.index("-o") + 1]
    objcopy_env = dict(os.environ, LD_LIBRARY_PATH=str(tc["sysroot"] / "lib"))

    def link(tag, cache=None):
        out = work / tag / Path(shipped_out).name
        out.parent.mkdir(parents=True)
        env = dict(os.environ, ZIG_VERBOSE_LINK="1")
        if cache:
            env["ZIG_GLOBAL_CACHE_DIR"] = str(cache)
        p = subprocess.run(
            ["zig", "cc", "-target", "aarch64-macos", "-o", str(out), "-Wl,-dead_strip",
             *inputs, *search, *libs],
            capture_output=True, text=True, env=env,
        )
        if p.returncode:
            fail(f"replay of the macOS link ({tag}) failed:\n{p.stderr[-2000:]}")
        lines = [ln for ln in p.stderr.splitlines() if ln.startswith("zig ld ")]
        if len(lines) != 1:
            fail(f"replay of the macOS link ({tag}) printed {len(lines)} link lines")
        run(str(tc["objcopy"]), "--strip-all", str(out), env=objcopy_env)
        return lines[0][len("zig ld "):].split(), out

    line, out = link("replay")
    if [shipped_out if a == str(out) else a for a in line] != args:
        fail("the replayed macOS link line differs from the build's")
    if out.read_bytes() != binary.read_bytes():
        fail(f"replayed link of {binary} is not byte-identical")

    # compiler-rt swapped for an empty archive in a copy of zig's cache.
    zig_cache = Path.home() / ".cache/zig"
    crt_path = Path(crt)
    if zig_cache not in crt_path.parents:
        fail(f"zig's compiler-rt is not in zig's cache: {crt}")
    cache = work / "zig-cache"
    shutil.copytree(zig_cache, cache, symlinks=True)
    (cache / crt_path.relative_to(zig_cache)).write_bytes(b"!<arch>\n")
    emptied = cache / crt_path.relative_to(zig_cache)
    line, out = link("no-compiler-rt", cache)
    if str(emptied) not in line:
        fail("the compiler-rt replay did not link the emptied archive")
    if emptied.read_bytes() != b"!<arch>\n":
        fail("zig rebuilt the emptied compiler-rt during the replay: the 0-byte proof does not hold")
    shutil.rmtree(cache)
    return out.read_bytes() == binary.read_bytes()


# ---------------------------------------------------------------------------------------------
# One architecture


def rust_block_end(text, open_at):
    """The index just past the `}` that closes the `{` at `open_at`, skipping comments, strings, raw
    strings and char literals; None when the braces do not close."""
    depth, i, n = 0, open_at, len(text)
    while i < n:
        c = text[i]
        if text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j
        elif text.startswith("/*", i):
            level, i = 1, i + 2
            while i < n and level:
                if text.startswith("/*", i):
                    level, i = level + 1, i + 2
                elif text.startswith("*/", i):
                    level, i = level - 1, i + 2
                else:
                    i += 1
        elif c == '"' or (c == "r" and re.match(r'r#*"', text[i:i + 40])
                          and not (i and (text[i - 1].isalnum() or text[i - 1] == "_"))):
            if c == "r":
                hashes = len(re.match(r"r(#*)", text[i:]).group(1))
                end = text.find('"' + "#" * hashes, i + 1 + hashes + 1)
                i = n if end < 0 else end + 1 + hashes
            else:
                i += 1
                while i < n and text[i] != '"':
                    i += 2 if text[i] == "\\" else 1
                i += 1
        elif c == "'":
            m = re.match(r"'(?:\\(?:u\{[0-9a-fA-F_]+\}|x[0-9a-fA-F]{2}|.)|[^\\'])'", text[i:i + 14])
            i += m.end() if m else 1  # a lifetime has no closing quote
        else:
            if c == "{":
                depth += 1
            elif c == "}":
                depth -= 1
                if depth == 0:
                    return i + 1
            i += 1
    return None


def strip_test_modules(text, name):
    """`text` without the bodies of its inline `#[cfg(test)] mod <name> { ... }` at column 0 (other
    attributes may follow `#[cfg(test)]`, over several lines). Only the module's own braces are cut;
    code after it stays. A module whose braces do not close stops the build."""
    gap = r"(?:\s|//[^\n]*)*"  # blank space and line comments between attributes
    head = re.compile(r"^#\[cfg\(test\)\]" + gap + r"(?:#\[[^\]]*\]" + gap + r")*(?:pub(?:\([a-z:\s]+\))?\s+)?"
                      r"mod\s+\w+\s*\{", re.M)
    out, pos = [], 0
    while True:
        m = head.search(text, pos)
        if not m:
            out.append(text[pos:])
            return "".join(out)
        end = rust_block_end(text, m.end() - 1)
        if end is None:
            fail(f"{name}: the braces of a #[cfg(test)] module do not close")
        out.append(text[pos:m.start()])
        pos = end


def compiled_in_data():
    """The files compiled into the binary by include_bytes! / include_str!, read from the source
    the build compiled: `src/` and `vendor/krilla/src/`. A file named `tests.rs` or under a
    `tests/` directory, or the body of an inline `#[cfg(test)] mod` at column 0 (cut by its own
    braces, `strip_test_modules`), is test code (compiled only under cfg(test)) and is skipped; that is the one rule by which a named file is
    known not to ship. Every other one must be a Liberation face
    (vendor/liberation-fonts/*.ttf) or one of krilla's ICC profiles (vendor/krilla/icc/), the two
    kinds of data the record has a line for; anything else stops the build."""
    fonts, icc = set(), set()
    macro = re.compile(r"include_(?:bytes|str)!\(\s*\"([^\"]+)\"\s*\)")
    for root in (REPO / "src", REPO / "vendor/krilla/src"):
        for f in sorted(root.rglob("*.rs")):
            rel = f.relative_to(root)
            if f.name == "tests.rs" or "tests" in rel.parts[:-1]:
                continue
            text = f.read_text()
            text = strip_test_modules(text, f.relative_to(REPO))
            if "include_bytes!" not in text and "include_str!" not in text:
                continue
            named = macro.findall(text)
            if len(named) != text.count("include_bytes!") + text.count("include_str!"):
                fail(f"{f.relative_to(REPO)}: an include_bytes!/include_str! the record cannot read")
            for n in named:
                target = (f.parent / n).resolve()
                if target.parent == (REPO / "vendor/liberation-fonts").resolve() \
                        and target.suffix == ".ttf":
                    fonts.add(target)
                elif target.parent == (REPO / "vendor/krilla/icc").resolve() \
                        and target.name in ICC_PROFILES:
                    icc.add(target)
                else:
                    fail(f"{f.relative_to(REPO)} compiles in {n}, which the record has no line for")
                if not target.is_file():
                    fail(f"{f.relative_to(REPO)} compiles in {n}, which does not exist")
    return sorted(fonts), sorted(icc)


def record_arch(out, triple, arch, target_dir, log, tc, version, archive, krilla_archive, own,
                compiled_in):
    macos = triple.endswith("-apple-darwin")
    deps = target_dir / triple / "release" / "deps"
    binary = target_dir / triple / "release" / NAME
    work = target_dir / "licence-record" / arch
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)

    args = final_link(log, deps, macos)
    zig_pin = tc["zig"]
    musl_ver, musl_url, musl_sha = ZIG_BUNDLED[zig_pin]["musl"]
    unwind_ver, unwind_url, unwind_sha = ZIG_BUNDLED[zig_pin]["libunwind"]
    crt_ver, crt_url, crt_sha = ZIG_BUNDLED[zig_pin]["compiler_rt"]
    dynamic = []
    if macos:
        loads, rpaths = macho_dylibs(binary)
        if rpaths:
            fail(f"{binary} carries an rpath {rpaths}: it could load libraries from elsewhere")
        bad = [n for c, n in loads if c != LC_LOAD_DYLIB or n not in MACOS_DYLIBS.values()]
        if bad:
            fail(f"{binary} loads {bad}, which are not the system libraries spec 0003 allows")
        dynamic = [n for _, n in loads]
        crt = macos_link_parts(args)[3]
        if crt is None:
            fail(f"{triple}: zig's compiler-rt is not on the link line")
        crt_empty = replay_macos(args, binary, work, tc, crt)
        contributions = None
    else:
        if "There is no dynamic section in this file." not in run("readelf", "-d", str(binary)):
            fail(f"{binary} has a dynamic section: it is not fully static")
        contributions = map_contributions(replay_with_map(args, binary, work))

    app, lib_names = app_crates(triple)
    sysroot = sysroot_crates(tc["library"])
    sys_lib_dir = tc["sysroot"] / "lib/rustlib" / triple / "lib"
    zig_cache = Path.home() / ".cache/zig"

    # Classify every input on the link line.
    used_sys, labels, musl_libc = set(), {}, None
    inputs, takes_value = [], {"-o", "-L", "-m", "-z", "--entry", "-e"}
    i = 0
    while i < len(args):
        a = args[i]
        if a == "-platform_version":
            i += 4
            continue
        if a in takes_value:
            i += 2
            continue
        if not a.startswith("-"):
            inputs.append(a)
        elif a.startswith("-l"):
            if not macos:
                fail(f"{triple}: the linker is given {a}, which the record does not cover (a Linux "
                     "library by name would get no line if it contributed 0 bytes)")
            inputs.append(a)
        i += 1
    search = [Path(a[2:]) for a in args if a.startswith("-L")]
    for path in inputs:
        p = Path(path)
        if macos and path.startswith("-l"):
            lib = path[2:]
            if lib not in MACOS_DYLIBS:
                fail(f"{triple}: the linker is given {path}, which the record does not cover")
            dirs = [tc["zig_lib"] / "libc/darwin", *search]
            others = [d / f"lib{lib}{ext}" for d in dirs for ext in (".dylib", ".a")
                      if (d / f"lib{lib}{ext}").exists()]
            if others:
                fail(f"{triple}: {path} could resolve to {others[0]}, not a text stub")
            stubs = [d / f"lib{lib}.tbd" for d in dirs]
            stub = next((s for s in stubs if s.is_file()), None)
            if stub is None or tbd_install_name(stub) != MACOS_DYLIBS[lib]:
                fail(f"{triple}: {path} does not resolve to a stub for {MACOS_DYLIBS[lib]}")
            labels[path] = f"system {MACOS_DYLIBS[lib]} (dynamic, not shipped)"
        elif p.suffix == ".rlib":
            m = re.match(r"^lib(.+)-[0-9a-f]+\.rlib$", p.name)
            crate = m and m.group(1)
            if crate and p.parent.resolve() == deps.resolve():
                if crate not in lib_names:
                    fail(f"{p.name} is linked but not in the crate list for {triple}")
                labels[path] = f"crate {' / '.join(sorted(lib_names[crate]))}"
            elif crate and p.parent == sys_lib_dir:
                if crate not in sysroot:
                    fail(f"sysroot {p.name} is linked but not in the toolchain's Cargo.lock")
                used_sys.add(crate)
                labels[path] = f"rust sysroot {sysroot[crate]['name']}"
            else:
                fail(f"rlib from an unexpected place is linked: {path}")
        elif p.parent.resolve() == deps.resolve() and re.match(r"^mdi_convert-.*\.rcgu\.o$", p.name):
            labels[path] = f"{NAME} objects"
        elif p.name == "symbols.o" and p.parent.parent.resolve() == deps.resolve():
            labels[path] = "rustc symbols.o"
        elif not macos and zig_cache in p.parents and p.name in ("crt1.o", "crti.o", "crtn.o",
                                                                 "libc.a"):
            labels[path] = f"zig musl {p.name}"
            if p.name == "libc.a":
                musl_libc = p
        elif not macos and zig_cache in p.parents and p.name == "libunwind.a":
            labels[path] = "zig libunwind.a"
        elif zig_cache in p.parents and p.name == "libcompiler_rt.a":
            labels[path] = "zig libcompiler_rt.a"
        else:
            fail(f"{triple}: the linker is given {path}, which the record does not cover")

    if macos:
        if not crt_empty:
            fail(f"{triple}: zig's compiler-rt contributes to the binary; spec 0003 says review "
                 "which of its functions came in before releasing")
        sizes = {path: (0 if label == "zig libcompiler_rt.a" else None)
                 for path, label in labels.items()}
    else:
        for source, size in contributions.items():
            if source == "<internal>":
                continue
            label = labels.get(source)
            if label is None:
                fail(f"{triple}: map shows {size} bytes from {source}, which is not on the "
                     "link line")
            if size and label == "zig libcompiler_rt.a":
                fail(f"{triple}: zig's compiler-rt contributes {size} bytes; spec 0003 says "
                     "review which of its functions came in before releasing")
        sizes = {path: contributions.get(path, 0) for path in labels}
        if musl_libc is None:
            fail(f"{triple}: zig's musl libc.a is not on the link line")
        versions = [
            elf_symbol_string(body, "__libc_version")
            for name, body in ar_members(musl_libc)
            if name.endswith("/version.o") or name == "version.o"
        ]
        if versions != [musl_ver]:
            fail(f"{triple}: linked libc.a reports musl {versions}, the record names {musl_ver}")

    # Data compiled in with include_bytes!: every file the source names must be in the binary byte
    # for byte (compiled_in_data says which files those are).
    shipped_bytes = binary.read_bytes()
    fonts_want, icc_want = compiled_in
    fonts_total = len(fonts_want)
    fonts_in = [f.name for f in fonts_want if f.read_bytes() in shipped_bytes]
    icc_in = [f.name for f in icc_want if f.read_bytes() in shipped_bytes]
    missing = sorted({f.name for f in fonts_want} - set(fonts_in)) + \
        sorted({f.name for f in icc_want} - set(icc_in))
    if missing:
        fail(f"{triple}: the source compiles in {missing}, but they are not in the binary byte for "
             "byte, so the record cannot tell what of them ships (stored another way?)")

    # --- entries and licence texts
    third = out / "third-party" / f"{NAME}-{arch}"
    lic_dir, src_dir = third / "licenses", third / "source"
    lic_dir.mkdir(parents=True)
    src_dir.mkdir()
    # Licence texts are keyed by component and version, so one version's file never stands in for
    # another's (the app and std can link two versions of one crate).
    entries, texts, versions = [], {}, {}

    def add_text(component, ver, name, content):
        dest = lic_dir / name
        if dest.exists() and dest.read_bytes() != content:
            fail(f"two different licence texts want the name {name}")
        dest.write_bytes(content)
        texts.setdefault((component, ver), []).append(dest)

    def add_files(component, ver, prefix, files):
        for f in files:
            add_text(component, ver, f"{prefix}-{f.name}", f.read_bytes())

    def entry(component, ver, licence, sha, source):
        if not licence or not ver or not sha or not re.fullmatch(r"[0-9a-f]{64}", sha):
            fail(f"{component}: cannot be pinned to an exact version, licence and source")
        line = (component, f"{ver} (statically linked)", licence, arch, sha, source)
        # The app and std can each link their own copy of the same crate version: one line.
        if line not in entries:
            entries.append(line)
            versions[line] = ver

    def pop_one(name):
        found = [k for k in app if k[0] == name]
        if len(found) > 1:
            fail(f"{triple}: two versions of {name} are in the crate graph")
        return app.pop(found[0]) if found else None

    if pop_one(NAME) is None:
        fail(f"{triple}: {NAME} is not in its own crate graph")
    # (crate, version) -> (version as its line gives it, source SHA-256, source): what ORIGINS
    # lines can be attached to.
    linked = {}
    own_expr, own_files, _, private = own
    if private:
        # Private (spec 0003 §9): the line names the exact source, which is not published.
        entry(NAME, version, own_expr, sha256(archive), f"private:{archive.name}")
    else:
        shutil.copy(archive, src_dir / archive.name)
        entry(NAME, version, own_expr, sha256(archive), archive.name)
    add_files(NAME, version, NAME, own_files)

    krilla = pop_one("krilla")
    if krilla:
        if not krilla["local"] or krilla["dir"].resolve() != (REPO / "vendor/krilla").resolve() \
                or krilla["version"] != KRILLA_VERSION:
            fail(f"krilla is not the patched {KRILLA_VERSION} in vendor/krilla")
        shutil.copy(krilla_archive, src_dir / krilla_archive.name)
        ksha = sha256(krilla_archive)
        kver = f"{KRILLA_VERSION} with {Path(KRILLA_PATCH).name}"
        linked[("krilla", KRILLA_VERSION)] = (kver, ksha, krilla_archive.name)
        entry("krilla", kver, krilla["licence"], ksha, krilla_archive.name)
        add_files("krilla", kver, "krilla", krilla_licence_files())
        if icc_in:
            name, iver = "Compact ICC Profiles (in krilla)", f"as in krilla {KRILLA_VERSION}"
            entry(name, iver, ICC_LICENCE, ksha, krilla_archive.name)
            add_text(name, iver, "krilla-icc-LICENSE",
                     (REPO / "vendor/krilla/icc/LICENSE").read_bytes())
    elif icc_in:
        fail(f"{triple}: krilla's ICC profiles are in the binary but krilla is not linked")

    if fonts_in:
        lib_ver, lib_url, lib_sha = liberation_source()
        entry("Liberation Fonts", lib_ver, LIBERATION_LICENCE, lib_sha, f"url:{lib_url}")
        add_text("Liberation Fonts", lib_ver, "liberation-fonts-LICENSE",
                 (REPO / "vendor/liberation-fonts/LICENSE").read_bytes())

    for key in sorted(app):
        c = app[key]
        name = c["name"]
        if c["local"]:
            fail(f"{name} is a local path dependency: it has no crates.io source")
        linked[(name, c["version"])] = (c["version"], c["checksum"], f"crate:{name} {c['version']}")
        entry(name, c["version"], c["licence"], c["checksum"], f"crate:{name} {c['version']}")
        add_files(name, c["version"], f"{name}-{c['version']}", root_licence_files(c["dir"]))

    rust_url, rust_sha = RUST_SOURCES[tc["rustc_version"]]
    std_parts = sorted(
        sysroot[c]["name"] for c in used_sys
        if not sysroot[c]["vendored"] and sysroot[c]["licence"] == STD_LICENCE
    )
    doc = tc["sysroot"] / "share/doc/rust"
    entry("Rust standard library", tc["rustc_version"], STD_LICENCE, rust_sha, f"url:{rust_url}")
    add_files("Rust standard library", tc["rustc_version"], "rust",
              [doc / "COPYRIGHT-library.html", doc / "licenses/MIT.txt",
               doc / "licenses/Apache-2.0.txt"])
    for crate in sorted(used_sys, key=lambda c: sysroot[c]["name"]):
        c = sysroot[crate]
        if c["vendored"]:
            entry(c["name"], c["version"], c["licence"], c["checksum"],
                  f"crate:{c['name']} {c['version']}")
            linked[(c["name"], c["version"])] = (c["version"], c["checksum"],
                                                 f"crate:{c['name']} {c['version']}")
            add_files(c["name"], c["version"], f"{c['name']}-{c['version']}",
                      root_licence_files(c["dir"]))
        elif c["licence"] != STD_LICENCE:
            entry(c["name"], c["version"], c["licence"], rust_sha, f"url:{rust_url}")
            add_files(c["name"], c["version"], f"{c['name']}-{c['version']}",
                      in_tree_licence_files(c["dir"], tc["library"]))

    # Code the crates took from elsewhere (spec 0003 §7, §11): one line per origin and crate.
    for origin in ORIGINS:
        read = {}
        for crate, version in origin["in"]:
            read.setdefault(crate, set()).add(version)
        for crate, version in sorted(linked):
            if crate in read and version not in read[crate]:
                fail(f"{crate} {version} is linked, but {origin['name']}'s code was read in {crate} "
                     f"{', '.join(sorted(read[crate]))} (spec 0003 §7): re-read its origins, then "
                     f"update ORIGINS and {NOTICES}/{origin['slug']}/NOTICE")
        files = origin_files(origin)
        for crate, version in origin["in"]:
            if (crate, version) not in linked:
                continue
            label, sha, source = linked[(crate, version)]
            component, over = f"{origin['name']} (in {crate})", f"as in {crate} {label}"
            entry(component, over, origin["licence"], sha, source)
            add_files(component, over, origin["slug"], files)
            for shipped, rel in origin.get("tree", {}).items():
                # The covered file as compiled (spec 0003 §11): from the tree that was built, and
                # byte for byte the one in the patched krilla archive.
                content = (REPO / rel).read_bytes()
                member = f"krilla-{KRILLA_VERSION}-patched/" + rel.removeprefix("vendor/krilla/")
                with tarfile.open(krilla_archive, "r:gz") as tar:
                    if tar.extractfile(member).read() != content:
                        fail(f"{rel} differs from {member} in {krilla_archive.name}")
                add_text(component, over, f"{origin['slug']}-{shipped}", content)
                if (lic_dir / f"{origin['slug']}-{shipped}").read_bytes() != content:
                    fail(f"{origin['slug']}-{shipped} is not byte for byte {rel}")

    if not macos:
        entry("musl", musl_ver, MUSL_LICENCE, musl_sha, f"url:{musl_url}")
        add_files("musl", musl_ver, "musl", [tc["zig_lib"] / "libc/musl/COPYRIGHT"])
        entry("libunwind", unwind_ver, LIBUNWIND_LICENCE, unwind_sha, f"url:{unwind_url}")
        add_files("libunwind", unwind_ver, "libunwind", [tc["zig_lib"] / "libunwind/LICENSE.TXT"])
    if "zig libcompiler_rt.a" in labels.values():
        entry("zig compiler-rt", crt_ver, COMPILER_RT_LICENCE, crt_sha, f"url:{crt_url}")
        add_text("zig compiler-rt", crt_ver, "zig-compiler-rt-LICENSE",
                 (tc["zig_lib"].parent / "LICENSE").read_bytes())
        # LLVM's project licence; every LLVM sub-project ships the same LICENSE.TXT.
        add_text("zig compiler-rt", crt_ver, "zig-compiler-rt-LLVM-LICENSE.TXT",
                 (tc["zig_lib"] / "libunwind/LICENSE.TXT").read_bytes())

    for e in entries:
        comp, licence = e[0], e[2]
        files = [normalised_text(f) for f in texts.get((comp, versions[e]), [])]
        if not licence_covered(licence, files):
            fail(f"{arch}: {comp} is {licence}, and its licence files do not contain that text")
        if any("\t" in field or "\n" in field for field in e):
            fail(f"{comp}: a field contains a tab or newline")

    (third / "entries.tsv").write_text("".join("\t".join(e) + "\n" for e in entries))
    ship = out / NAME / arch / NAME
    ship.parent.mkdir(parents=True)
    shutil.copy2(binary, ship)

    summary = {}
    for path, label in labels.items():
        size = sizes[path]
        prev = summary.get(label, 0)
        summary[label] = None if size is None or prev is None else prev + size
    return {
        "arch": arch,
        "triple": triple,
        "sha256": sha256(ship),
        "std_parts": std_parts,
        "musl": None if macos else musl_ver,
        "dynamic": dynamic,
        "inputs": summary,
        "entries": len(entries),
        "fonts": fonts_in,
        "fonts_total": fonts_total,
        "icc": icc_in,
    }


def main(argv):
    if argv == ["--self-test"]:
        sys.exit(0 if self_test() else 1)
    if len(argv) < 3:
        sys.exit(__doc__)
    out, archive = Path(argv[0]), Path(argv[1]).resolve()
    tc = toolchain_info()
    meta = json.loads(run("cargo", "metadata", "--no-deps", "--format-version", "1", cwd=REPO))
    pkg = next(p for p in meta["packages"] if p["name"] == NAME)
    version = pkg["version"]
    commit = os.environ.get("MDI_COMMIT", "")
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        fail("MDI_COMMIT does not name a commit: build through scripts/build-release.sh")
    name = f"{NAME}-{version}-{commit[:12]}"
    if archive.name != f"{name}.tar.gz" or not archive.is_file():
        fail(f"the source archive must be {name}.tar.gz, made by git archive of {commit}")
    check_source_archive(archive, name)
    own = own_licence({"licence": pkg["license"] and normalise_licence(pkg["license"])})
    compiled_in = compiled_in_data()

    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    krilla_archive = out.parent / f"krilla-{KRILLA_VERSION}-patched.tar.gz"
    make_krilla_archive(krilla_archive)

    results = []
    try:
        for spec in argv[2:]:
            # The target directory may hold a colon; triple and arch never do, the log is last.
            triple, arch, rest = spec.split(":", 2)
            target_dir, log = rest.rsplit(":", 1)
            results.append(record_arch(out, triple, arch, Path(target_dir), Path(log), tc,
                                       version, archive, krilla_archive, own, compiled_in))
    finally:
        krilla_archive.unlink()

    lines = [f"{NAME} {version}", f"commit          {commit}"]
    if own[2]:
        lines += [
            "",
            "TEST BUILD: Cargo.toml has no licence; mdi-convert's line carries",
            f"MDI_LICENSE_FOR_TEST ({own[0]}). Not for release (scripts/publish-dist.sh refuses it).",
        ]
    elif own[3]:
        lines += [
            "",
            f"mdi-convert is private ({own[0]}, spec 0003 §9): all rights reserved;",
            "its own source archive is named on its line but not in source/.",
            "That covers mdi-convert's own code only: every other component is under its own licence.",
        ]
    lines += [
        "",
        "Toolchain (each checked against its pin):",
        f"  rustc           {tc['rustc']}",
        f"  cargo           {tc['cargo']}",
        f"  zig             {tc['zig']} ({tc['zig_cc']})",
        f"  cargo-zigbuild  {tc['zigbuild']}",
        "",
        "Binaries:",
    ]
    lines += [f"  {NAME}/{r['arch']}/{NAME}  {r['triple']}  sha256 {r['sha256']}"
              for r in results]
    lines += [
        "",
        "Link evidence (spec 0003 §6): zig's final link, replayed, gave a byte-identical binary.",
        "Linux: no dynamic section (readelf -d); ld.lld replayed with -Map; the map's per-input",
        "byte counts are below (0 = given to the linker, contributed nothing).",
        "macOS: zig's own Mach-O linker writes no map, so bytes per input are not counted (-);",
        "zig's compiler-rt is shown 0 because the replay with it emptied was byte-identical too.",
        "The system libraries it loads are part of macOS: named here, not shipped.",
    ]
    for r in results:
        head = f"{r['arch']} ({r['triple']}): {r['entries']} entries"
        if r["musl"]:
            head += f", musl __libc_version {r['musl']}"
        lines += ["", head]
        if r["dynamic"]:
            lines.append(f"  Loads dynamically (system, not shipped): {', '.join(r['dynamic'])}")
        lines.append(f"  Rust standard library line covers: {', '.join(r['std_parts'])}")
        lines.append(f"  Compiled in: {len(r['fonts'])} of {r['fonts_total']} Liberation faces; "
                     f"krilla ICC profiles {', '.join(r['icc']) or 'none'}")
        width = max(len(k) for k in r["inputs"])
        lines += [f"  {label:<{width}}  {'-' if size is None else size:>9}"
                  for label, size in sorted(r["inputs"].items())]
    (out / "BUILD_INFO.txt").write_text("\n".join(lines) + "\n")

    # BUILD_INFO.txt is covered too, so its TEST BUILD lines are under the sums.
    sums = sorted(p.relative_to(out).as_posix() for p in out.rglob("*") if p.is_file())
    (out / "SHA256SUMS").write_text("".join(f"{sha256(out / p)}  {p}\n" for p in sums))


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except (RecordError, subprocess.CalledProcessError) as e:
        detail = e.stderr if isinstance(e, subprocess.CalledProcessError) else ""
        sys.exit(f"licence-record: FAILED: {e}\n{detail}")
