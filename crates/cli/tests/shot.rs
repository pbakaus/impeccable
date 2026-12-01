//! `impeccable shot`: a page is required, and `--out` takes a folder, not a
//! flag; with a browser it writes one PNG per viewport at that viewport's size
//! and prints each path.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("impeccable-shot-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

fn run(cwd: &Path, args: &[&str]) -> Output {
    let home = cwd.join(".impeccable-test-home");
    let _ = std::fs::create_dir_all(&home);
    Command::new(env!("CARGO_BIN_EXE_impeccable"))
        .arg("shot")
        .args(args)
        .current_dir(cwd)
        .env("IMPECCABLE_NO_UPDATE_CHECK", "1")
        .env("IMPECCABLE_CREDENTIAL_STORE", "file")
        .env("IMPECCABLE_HOME", &home)
        .output()
        .unwrap()
}

fn has_browser() -> bool {
    let env = std::env::vars().collect();
    impeccable_browser::discovery::find_browser(&env).is_ok()
}

/// A PNG's width and height, from its IHDR chunk.
fn png_size(bytes: &[u8]) -> (u32, u32) {
    assert_eq!(&bytes[1..4], b"PNG");
    let be = |i: usize| u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap());
    (be(16), be(20))
}

#[test]
fn a_page_is_required() {
    let dir = scratch("usage");
    std::fs::write(dir.join("index.html"), "<p>hi</p>").unwrap();
    for args in [
        &[][..],
        &["missing.html"][..],
        &["index.html", "--viewport", "wide"][..],
        &["index.html", "--out", "--full"][..],
    ] {
        let out = run(&dir, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn each_viewport_is_one_png_at_its_size() {
    if !has_browser() {
        eprintln!("skip: no installed browser found");
        return;
    }
    let dir = scratch("sizes");
    std::fs::write(dir.join("index.html"), "<!doctype html><h1>Seeds</h1><p style=\"height: 3000px\">Tall</p>").unwrap();
    let out = run(&dir, &["index.html"]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{text}{}", String::from_utf8_lossy(&out.stderr));
    let shots = Path::new(".impeccable").join("shots");
    let expected = format!("{}\n{}\n", shots.join("1440x900.png").display(), shots.join("390x844.png").display());
    assert_eq!(text, expected);
    assert_eq!(png_size(&std::fs::read(dir.join(".impeccable/shots/390x844.png")).unwrap()), (390, 844));
    assert!(std::fs::read_to_string(dir.join(".impeccable/shots/.gitignore")).unwrap().ends_with("\n*\n"));

    let out = run(&dir, &["index.html", "--viewport", "800x600", "--full", "--out", "looks"]);
    assert_eq!(String::from_utf8_lossy(&out.stdout), format!("{}\n", Path::new("looks").join("800x600-full.png").display()));
    let (w, h) = png_size(&std::fs::read(dir.join("looks/800x600-full.png")).unwrap());
    assert!(w == 800 && h > 3000, "{w}x{h}");
}

#[test]
fn a_page_that_scrolls_itself_smoothly_is_captured_from_the_top() {
    if !has_browser() {
        eprintln!("skip: no installed browser found");
        return;
    }
    let dir = scratch("smooth");
    let page = |script: &str| {
        format!(
            "<!doctype html><style>html {{ scroll-behavior: smooth; }} body {{ margin: 0; }}
             div {{ height: 900px; }} .a {{ background: #c33; }} .b {{ background: #33c; }} .c {{ background: #3c3; }}</style>
             <div class=\"a\"></div><div class=\"b\"></div><div class=\"c\"></div>{script}"
        )
    };
    std::fs::write(dir.join("still.html"), page("")).unwrap();
    std::fs::write(dir.join("moved.html"), page("<script>addEventListener('load', () => scrollTo(0, 1800));</script>")).unwrap();
    for name in ["still", "moved"] {
        let out = run(&dir, &[&format!("{name}.html"), "--viewport", "390x844", "--out", name]);
        assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    }
    let shot = |name: &str| std::fs::read(dir.join(name).join("390x844.png")).unwrap();
    assert!(shot("still") == shot("moved"), "the capture of a page that scrolled itself is not its top");
}

#[test]
fn view_flags_stay_hidden_and_reject_unknown_names() {
    let dir = scratch("view-flags");
    std::fs::write(dir.join("index.html"), "<p>hi</p>").unwrap();
    let help = run(&dir, &["--help"]);
    assert_eq!(help.status.code(), Some(0));
    let help_out = String::from_utf8_lossy(&help.stdout);
    assert!(!help_out.contains("--view "), "help leaked --view: {help_out}");
    assert!(!help_out.contains("--sheet"), "help leaked --sheet: {help_out}");

    for args in [
        &["index.html", "--view"][..],
        &["index.html", "--view", "bogus"][..],
        &["index.html", "--view", "boxes,bogus"][..],
    ] {
        let out = run(&dir, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn views_and_sheet_render_deterministically() {
    if !has_browser() {
        eprintln!("skip: no installed browser found");
        return;
    }
    let dir = scratch("views");
    std::fs::write(
        dir.join("index.html"),
        r#"<!doctype html>
        <style>
          body { margin: 0; padding: 32px; font-family: sans-serif; background: #fff; color: #111; }
          .stack { display: flex; flex-direction: column; gap: 16px; width: 420px; }
          .card { padding: 16px; border: 1px solid #d0d5dd; border-radius: 10px; background: #f8fafc; }
          .row { display: flex; gap: 12px; align-items: baseline; }
          button { background: #1d4ed8; color: #fff; border: 0; border-radius: 8px; padding: 10px 18px; }
        </style>
        <div class="stack">
          <h1>Heading</h1>
          <div class="card"><div class="row"><span>Alpha</span><span>Beta</span></div></div>
          <div class="card" style="margin-left: 4px"><p>Shifted card body line.</p></div>
          <button>Primary Action</button>
        </div>"#,
    )
    .unwrap();
    let views = "boxes,guides,gaps,squint,gray,notan,weight,mirror";
    let out_a = run(&dir, &["index.html", "--viewport", "640x480", "--view", views, "--sheet", "--out", "a"]);
    assert_eq!(out_a.status.code(), Some(0), "{}", String::from_utf8_lossy(&out_a.stderr));
    let out_b = run(&dir, &["index.html", "--viewport", "640x480", "--view", views, "--sheet", "--out", "b"]);
    assert_eq!(out_b.status.code(), Some(0), "{}", String::from_utf8_lossy(&out_b.stderr));

    for suffix in ["", "-boxes", "-guides", "-gaps", "-squint", "-gray", "-notan", "-weight", "-mirror", "-sheet"] {
        let name = format!("640x480{suffix}.png");
        let a = std::fs::read(dir.join("a").join(&name)).unwrap_or_else(|e| panic!("missing a/{name}: {e}"));
        let b = std::fs::read(dir.join("b").join(&name)).unwrap_or_else(|e| panic!("missing b/{name}: {e}"));
        let (w, h) = png_size(&a);
        if suffix == "-sheet" {
            assert!(w > 640 && h > 480, "sheet too small: {w}x{h}");
        } else {
            assert_eq!((w, h), (640, 480), "{name}");
        }
        assert_eq!(a, b, "{name} was not deterministic across runs");
    }

    // Default `--sheet` (without `--view`) includes only raw + boxes + guides + gaps in a 2x2 sheet.
    let def = run(&dir, &["index.html", "--viewport", "640x480", "--sheet", "--out", "default-sheet"]);
    assert_eq!(def.status.code(), Some(0), "{}", String::from_utf8_lossy(&def.stderr));
    for expected in ["640x480.png", "640x480-boxes.png", "640x480-guides.png", "640x480-gaps.png", "640x480-sheet.png"] {
        assert!(dir.join("default-sheet").join(expected).exists(), "missing default sheet output {expected}");
    }
    for omitted in ["640x480-squint.png", "640x480-gray.png", "640x480-notan.png", "640x480-weight.png", "640x480-mirror.png"] {
        assert!(!dir.join("default-sheet").join(omitted).exists(), "default sheet unexpectedly rendered {omitted}");
    }
}

#[test]
fn guides_is_identical_to_hairlines_on_clean_page_and_highlights_verified_2px_shift() {
    if !has_browser() {
        eprintln!("skip: no installed browser found");
        return;
    }
    let dir = scratch("guides-align");
    let page = |shift: &str| {
        format!(
            r#"<!doctype html><style>
              body {{ margin: 0; padding: 48px; background: #fff; }}
              .b {{ width: 280px; height: 40px; background: #3a5bd9; margin-bottom: 16px; }}
            </style>
            <div class="b"></div><div class="b"></div><div class="b" style="{shift}"></div>"#
        )
    };
    std::fs::write(dir.join("clean.html"), page("")).unwrap();
    std::fs::write(dir.join("shifted.html"), page("margin-left: 2px")).unwrap();

    let out_clean = run(&dir, &["clean.html", "--viewport", "640x480", "--view", "guides,guides-hairlines", "--out", "clean"]);
    assert_eq!(out_clean.status.code(), Some(0), "{}", String::from_utf8_lossy(&out_clean.stderr));
    let clean_g = std::fs::read(dir.join("clean/640x480-guides.png")).unwrap();
    let clean_h = std::fs::read(dir.join("clean/640x480-guides-hairlines.png")).unwrap();
    assert_eq!(clean_g, clean_h, "clean page guides must be byte-identical to hairlines-only");

    let out_shift = run(&dir, &["shifted.html", "--viewport", "640x480", "--view", "guides,guides-hairlines", "--out", "shifted"]);
    assert_eq!(out_shift.status.code(), Some(0), "{}", String::from_utf8_lossy(&out_shift.stderr));
    let shift_g = std::fs::read(dir.join("shifted/640x480-guides.png")).unwrap();
    let shift_h = std::fs::read(dir.join("shifted/640x480-guides-hairlines.png")).unwrap();
    assert_ne!(shift_g, shift_h, "verified 2px shift must paint align highlight onto guides");
}
