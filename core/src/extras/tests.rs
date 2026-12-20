// Tests of the extras: masking, command log, terminal / quick look commands, images and the timeline.
// The ones that need svn use throw-away repositories (file:// URLs) and are skipped without it.
// Nothing here starts a terminal, Quick Look or any other program with a window.

use std::io::Cursor;
use std::path::Path;

use super::cmdlog::{self, command_line, redact_args, redact_text, truncate_utf8, Filter, Store, MASK};
use super::image::{self, Source};
use super::preview;
use super::terminal;
use super::timeline::{self, TargetRaw, TargetSpec};
use crate::rpc::Ctx;
use crate::snapshot::tests::{none, svn, tools_available, write, Fixture};
use crate::svn::error::ErrorKind;
use crate::svn::executor::{execute_svn, execute_svn_bytes};
use crate::svn::types::{SvnLogEntry, SvnLogPath};

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("opensvn-extras-{tag}-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

// ---- masking ------------------------------------------------------------------------------------

#[test]
fn every_kind_of_secret_is_masked_in_arguments() {
    let masked = redact_args(&strings(&["--non-interactive", "--username", "bob", "--password", "s3cret", "list", "--", "https://bob:p%40ss@svn.example.com/repo"]));
    assert_eq!(masked[3], "--password");
    assert_eq!(masked[4], MASK);
    assert_eq!(masked[2], "bob");
    assert_eq!(masked[7], format!("https://bob:{MASK}@svn.example.com/repo"));

    let joined = redact_args(&strings(&["--password=s3cret", "--passphrase", "pp", "--ssl-client-cert-password=zz", "--token", "tk"]));
    assert_eq!(joined, vec![format!("--password={MASK}"), "--passphrase".into(), MASK.into(), format!("--ssl-client-cert-password={MASK}"), "--token".into(), MASK.into()]);

    // Secret config options, both spellings; a harmless one stays.
    let cfg = redact_args(&strings(&["--config-option", "servers:global:ssl-client-cert-password=hunter2", "--config-option=servers:global:http-timeout=30"]));
    assert_eq!(cfg[1], format!("servers:global:ssl-client-cert-password={MASK}"));
    assert_eq!(cfg[2], "--config-option=servers:global:http-timeout=30");
    let tunnel = redact_args(&strings(&["--config-option", "config:tunnels:ssh=sshpass -p password123 ssh", "--config-option", "config:tunnels:ssh=ssh -i /k"]));
    assert_eq!(tunnel[1], format!("config:tunnels:ssh={MASK}"));
    assert_eq!(tunnel[3], "config:tunnels:ssh=ssh -i /k");

    // Things that look similar but are not secrets stay as they are.
    let plain = redact_args(&strings(&["--password-from-stdin", "log", "svn+ssh://bob@host/repo", "https://host:8443/trunk/a.txt@5", "--username", "alice"]));
    assert_eq!(plain, strings(&["--password-from-stdin", "log", "svn+ssh://bob@host/repo", "https://host:8443/trunk/a.txt@5", "--username", "alice"]));
}

#[test]
fn passwords_in_output_text_are_masked_too() {
    let text = "svn: E170013: Unable to connect to https://bob:hunter2@svn.example.com/r\nsee 'http://a:b@c.d' and svn://x@y/z";
    let out = redact_text(text);
    assert!(!out.contains("hunter2") && !out.contains(":b@"));
    assert!(out.contains(&format!("https://bob:{MASK}@svn.example.com/r")));
    assert!(out.contains(&format!("http://a:{MASK}@c.d")));
    assert!(out.contains("svn://x@y/z"));
}

#[test]
fn output_is_cut_at_64_kb_on_a_character_boundary() {
    let text = "中".repeat(40_000);
    let (cut, truncated) = truncate_utf8(&text, cmdlog::MAX_OUTPUT_BYTES);
    assert!(truncated);
    assert!(cut.len() <= cmdlog::MAX_OUTPUT_BYTES && cut.len() > cmdlog::MAX_OUTPUT_BYTES - 4);
    assert!(cut.chars().all(|c| c == '中'));
    assert_eq!(truncate_utf8("short", 100), ("short".to_string(), false));
}

#[test]
fn command_line_quotes_arguments_with_spaces() {
    assert_eq!(command_line(&strings(&["--non-interactive", "log", "a b"])), "svn --non-interactive log \"a b\"");
}

// ---- the command log file -----------------------------------------------------------------------

#[test]
fn records_are_stored_listed_filtered_noted_and_exported_masked() {
    let dir = temp_dir("cmdlog");
    let store = Store::open(&dir.join("log.sqlite")).unwrap();
    let a = store.begin(&strings(&["--non-interactive", "status", "--xml"]), Some("/tmp/wc-one")).unwrap();
    store.finish(a, 40, "ok", "<status/>", "", None);
    let b = store.begin(&strings(&["--non-interactive", "update", "--password", "s3cret", "https://u:pw0rd@h/r"]), None).unwrap();
    store.finish(b, 12_500, "failed", "", "svn: E170013: cannot reach https://u:pw0rd@h/r", None);
    let c = store.begin(&strings(&["--non-interactive", "cat", "-r", "5", "file:///x.png"]), None).unwrap();
    store.finish(c, 7, "ok", "", "", Some(190_000));
    let running = store.begin(&strings(&["--non-interactive", "log"]), None).unwrap();

    let all = store.list(&Filter::default(), 0, 100).unwrap();
    assert_eq!(all.total, 4);
    assert_eq!(all.items[0].id, running);
    assert_eq!(all.items[0].result, "running");
    assert_eq!(all.items[0].duration_ms, None);
    assert_eq!(all.items.iter().find(|i| i.id == c).unwrap().binary_size, Some(190_000));
    assert_eq!(all.items.iter().find(|i| i.id == a).unwrap().subcommand, "status");

    let entry = store.get(b).unwrap().unwrap();
    assert!(entry.args.contains(&MASK.to_string()));
    for field in [&entry.item.command, &entry.stderr, &entry.stdout, &entry.args.join(" ")] {
        assert!(!field.contains("s3cret") && !field.contains("pw0rd"), "leaked: {field}");
    }
    // Binary output is not stored at all.
    let bin = store.get(c).unwrap().unwrap();
    assert_eq!((bin.stdout.as_str(), bin.stderr.as_str()), ("", ""));

    let failed = store.list(&Filter { result: Some("failed".into()), ..Filter::default() }, 0, 10).unwrap();
    assert_eq!(failed.items.iter().map(|i| i.id).collect::<Vec<_>>(), vec![b]);
    let slow = store.list(&Filter { result: Some("slow".into()), ..Filter::default() }, 0, 10).unwrap();
    assert_eq!(slow.total, 1);
    let by_wc = store.list(&Filter { wc: Some("/nowhere".into()), ..Filter::default() }, 0, 10).unwrap();
    assert_eq!(by_wc.total, 0);
    // Search: command, output, note; `%` and `_` are plain characters.
    assert_eq!(store.list(&Filter { query: Some("STATUS".into()), ..Filter::default() }, 0, 10).unwrap().total, 1);
    assert_eq!(store.list(&Filter { query: Some("<status/>".into()), ..Filter::default() }, 0, 10).unwrap().total, 1);
    assert_eq!(store.list(&Filter { query: Some("%".into()), ..Filter::default() }, 0, 10).unwrap().total, 0);
    assert!(store.set_note(a, "  查过这条  ").unwrap());
    assert_eq!(store.list(&Filter { query: Some("查过".into()), ..Filter::default() }, 0, 10).unwrap().total, 1);
    assert!(store.get(a).unwrap().unwrap().item.has_note);
    assert!(!store.set_note(9999, "x").unwrap());
    // Paging.
    let page = store.list(&Filter::default(), 1, 2).unwrap();
    assert_eq!((page.items.len(), page.total), (2, 4));

    let text = store.export(&Filter::default(), "text").unwrap();
    assert!(text.contains("svn --non-interactive status --xml") && text.contains("备注：查过这条") && text.contains("二进制内容"));
    assert!(!text.contains("s3cret") && !text.contains("pw0rd"));
    let json = store.export(&Filter { result: Some("failed".into()), ..Filter::default() }, "json").unwrap();
    assert!(json.contains("\"result\": \"failed\"") && !json.contains("pw0rd"));

    assert!(store.stats().unwrap().size_bytes > 0);
    assert_eq!(store.clear().unwrap(), 4);
    assert_eq!(store.list(&Filter::default(), 0, 10).unwrap().total, 0);
    drop(store);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn old_records_are_cleaned_but_those_with_a_note_stay() {
    let dir = temp_dir("retention");
    let file = dir.join("log.sqlite");
    let store = Store::open(&file).unwrap();
    let make = |note: &str, age_days: i64| {
        let id = store.begin(&strings(&["--non-interactive", "info"]), None).unwrap();
        store.finish(id, 1, "ok", "x", "", None);
        if !note.is_empty() {
            store.set_note(id, note).unwrap();
        }
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64 - age_days * 86_400_000;
        store.conn.lock().unwrap().execute("UPDATE cmdlog SET started_ms = ?2 WHERE id = ?1", rusqlite::params![id, ms]).unwrap();
        id
    };
    let old = make("", 40);
    let old_noted = make("留着", 40);
    let recent = make("", 5);
    let in_window = make("", 20);
    assert_eq!(store.cleanup(30), 1);
    let left: Vec<i64> = store.list(&Filter::default(), 0, 10).unwrap().items.iter().map(|i| i.id).collect();
    assert!(!left.contains(&old) && left.contains(&old_noted) && left.contains(&recent) && left.contains(&in_window));
    assert_eq!(store.cleanup(7), 1, "the 20 day old one goes with 7 days");
    // A record left `running` by a process that ended is closed when the file is opened again.
    let stuck = store.begin(&strings(&["--non-interactive", "log"]), None).unwrap();
    drop(store);
    let again = Store::open(&file).unwrap();
    assert_eq!(again.get(stuck).unwrap().unwrap().item.result, "cancelled");
    drop(again);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_working_copy_of_a_call_is_found_by_its_svn_folder() {
    let dir = temp_dir("wcroot");
    let wc = dir.join("proj");
    std::fs::create_dir_all(wc.join(".svn")).unwrap();
    std::fs::create_dir_all(wc.join("src/deep")).unwrap();
    let store = Store::open(&dir.join("log.sqlite")).unwrap();
    let id = store.begin(&strings(&["--non-interactive", "status"]), Some(wc.join("src/deep").to_str().unwrap())).unwrap();
    let item = store.get(id).unwrap().unwrap().item;
    assert_eq!(item.wc.as_deref(), Some(wc.to_str().unwrap()));
    assert!(item.cwd.unwrap().ends_with("deep"));
    drop(store);
    std::fs::remove_dir_all(&dir).ok();
}

// The executor writes one record per call, never stores binary output, masks secrets and keeps working
// when the log cannot be written.
#[tokio::test]
async fn the_executor_records_calls_and_survives_a_broken_log() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("wc", &[("pic.bin", "bin\0ary\u{1}data"), ("a.txt", "a\n")]);
    let dir = temp_dir("exec");
    let store = std::sync::Arc::new(Store::open(&dir.join("log.sqlite")).unwrap());
    cmdlog::install(Some(store.clone()));
    let by_wc = |extra: Option<&str>| Filter { wc: Some(wc.clone()), query: extra.map(str::to_string), ..Filter::default() };

    execute_svn(&["status", "--xml"], Some(&wc)).await.unwrap();
    let bytes = execute_svn_bytes(&["cat", "-r", "BASE", "--", "pic.bin"], Some(&wc)).await.unwrap();
    assert!(execute_svn(&["info", "--password", "s3cret-pw", "--", "nonexistent-file"], Some(&wc)).await.is_err());

    let list = store.list(&by_wc(None), 0, 50).unwrap();
    let find = |sub: &str| list.items.iter().find(|i| i.subcommand == sub).unwrap_or_else(|| panic!("no {sub} record in {:?}", list.items)).clone();
    let status = find("status");
    assert_eq!(status.result, "ok");
    assert!(status.duration_ms.is_some() && status.command.starts_with("svn --non-interactive status"));
    assert!(store.get(status.id).unwrap().unwrap().stdout.contains("<status"));
    let cat = find("cat");
    assert_eq!(cat.binary_size, Some(bytes.len() as u64));
    let cat_full = store.get(cat.id).unwrap().unwrap();
    assert!(cat_full.stdout.is_empty());
    let failed = find("info");
    assert_eq!(failed.result, "failed");
    let failed_full = store.get(failed.id).unwrap().unwrap();
    assert!(!format!("{failed_full:?}").contains("s3cret-pw"), "{failed_full:?}");
    assert!(failed_full.args.contains(&MASK.to_string()));

    // The log breaks (table gone): the call still succeeds and returns its output.
    store.conn.lock().unwrap().execute_batch("DROP TABLE cmdlog").unwrap();
    let out = execute_svn(&["status", "--xml"], Some(&wc)).await.unwrap();
    assert!(out.contains("<status"));
    // And with no log at all.
    cmdlog::install(None);
    assert!(execute_svn(&["status", "--xml"], Some(&wc)).await.is_ok());
    drop(store);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_log_file_that_cannot_be_opened_means_no_recording() {
    let dir = temp_dir("badlog");
    // A directory where the file should be.
    std::fs::create_dir_all(dir.join("cmdlog.sqlite")).unwrap();
    assert!(Store::open(&dir.join("cmdlog.sqlite")).is_err());
    std::fs::remove_dir_all(&dir).ok();
}

// ---- terminal and quick look --------------------------------------------------------------------

#[test]
fn terminal_commands_are_built_argument_by_argument() {
    let dir = "/Users/me/my project/it's $HOME";
    let t = terminal::plan("terminal", "macos", dir).unwrap();
    assert_eq!((t.program.as_str(), t.args.clone()), ("open", strings(&["-a", "Terminal", dir])));
    let i = terminal::plan("iterm", "macos", dir).unwrap();
    assert_eq!(i.args, strings(&["-a", "iTerm", dir]));
    let w = terminal::plan("windows_terminal", "windows", r"C:\My Files\proj").unwrap();
    assert_eq!((w.program.as_str(), w.args.clone()), ("wt", strings(&["-d", r"C:\My Files\proj"])));
    let p = terminal::plan("powershell", "windows", r"C:\it's").unwrap();
    assert_eq!(p.args, strings(&["-NoExit", "-Command", r"Set-Location -LiteralPath 'C:\it''s'"]));
    let c = terminal::plan("cmd", "windows", r"C:\My Files").unwrap();
    assert_eq!((c.program.as_str(), c.args.clone(), c.cwd.as_deref()), ("cmd", strings(&["/K"]), Some(r"C:\My Files")));
    // A terminal of the other system is not available.
    assert_eq!(terminal::plan("iterm", "windows", dir).unwrap_err().kind, ErrorKind::ToolNotFound);
}

#[test]
fn the_terminal_choice_follows_the_setting_the_default_and_what_is_installed() {
    let only_terminal = |a: &str| a == "terminal";
    let both = |_: &str| true;
    assert_eq!(terminal::choose(None, "macos", &only_terminal).unwrap(), "terminal");
    assert_eq!(terminal::choose(Some("iterm"), "macos", &both).unwrap(), "iterm");
    // The chosen one is missing: tool_not_found, with the ones that can be used.
    let e = terminal::choose(Some("iterm"), "macos", &only_terminal).unwrap_err();
    assert_eq!(e.kind, ErrorKind::ToolNotFound);
    assert!(e.message.contains("iTerm") && e.message.contains("终端"));
    assert_eq!(e.file.as_ref().unwrap().candidates, vec!["terminal".to_string()]);
    // Windows: Windows Terminal when there, else PowerShell.
    assert_eq!(terminal::choose(None, "windows", &both).unwrap(), "windows_terminal");
    assert_eq!(terminal::choose(None, "windows", &|a: &str| a != "windows_terminal").unwrap(), "powershell");
    // Nothing found.
    let none_found = terminal::choose(None, "macos", &|_: &str| false).unwrap_err();
    assert_eq!(none_found.kind, ErrorKind::ToolNotFound);
    assert!(none_found.file.unwrap().candidates.is_empty());
    // A name no platform knows.
    assert!(terminal::choose(Some("bogus"), "macos", &both).is_err());
}

#[test]
fn a_file_is_opened_through_its_folder_and_missing_folders_are_refused() {
    let dir = temp_dir("folder");
    std::fs::write(dir.join("a.txt"), "x").unwrap();
    assert_eq!(terminal::folder_of(dir.to_str().unwrap()).unwrap(), dir.to_str().unwrap());
    assert_eq!(terminal::folder_of(dir.join("a.txt").to_str().unwrap()).unwrap(), dir.to_str().unwrap());
    assert_eq!(terminal::folder_of(dir.join("nope").to_str().unwrap()).unwrap_err().kind, ErrorKind::NotFound);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn settings_take_the_terminal_and_the_retention_of_the_log() {
    let base = crate::svn::store::Settings::default();
    assert_eq!(base.cmdlog_retention_days, 30);
    let patch = |v: serde_json::Value| crate::svn::store::apply_settings_patch(&base, &v);
    assert_eq!(patch(serde_json::json!({ "cmdlog_retention_days": 90 })).unwrap().cmdlog_retention_days, 90);
    assert!(patch(serde_json::json!({ "cmdlog_retention_days": 14 })).is_err());
    assert_eq!(patch(serde_json::json!({ "terminal_app": "iterm" })).unwrap().terminal_app.as_deref(), Some("iterm"));
    assert_eq!(patch(serde_json::json!({ "terminal_app": null })).unwrap().terminal_app, None);
    assert!(patch(serde_json::json!({ "terminal_app": "xterm" })).is_err());
}

#[test]
fn quick_look_is_one_argument_per_file_and_wants_full_paths() {
    let plan = preview::quick_look_plan(&strings(&["/a b/one.png", "/tmp/two.txt"])).unwrap();
    assert_eq!((plan.program.as_str(), plan.args), ("qlmanage", strings(&["-p", "/a b/one.png", "/tmp/two.txt"])));
    assert!(preview::quick_look_plan(&[]).is_err());
    assert!(preview::quick_look_plan(&strings(&["relative.png"])).is_err());
    assert!(preview::quick_look_plan(&strings(&["-evil"])).is_err());
}

#[test]
fn exported_files_get_a_safe_name() {
    assert_eq!(preview::export_name("https://h/svn/trunk/My%20File%20(1).png"), "My File (1).png");
    assert_eq!(preview::export_name("https://h/svn/trunk/a%2Fb%5Cc.txt"), "a_b_c.txt");
    assert_eq!(preview::export_name("https://h/svn/trunk/"), "trunk");
    assert_eq!(preview::export_name("https://h/.."), "文件");
}

#[test]
fn preview_file_tells_text_images_pdf_and_the_rest() {
    let dir = temp_dir("preview");
    let put = |name: &str, bytes: &[u8]| {
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p.to_string_lossy().into_owned()
    };
    let text = preview::preview_file(&put("a.txt", "第一行\nsecond\n".as_bytes()), None).unwrap();
    assert_eq!((text.kind.as_str(), text.truncated), ("text", false));
    assert_eq!(text.text.as_deref(), Some("第一行\nsecond\n"));
    // Cut text: not in the middle of a character.
    let long = "中".repeat(2000);
    let cut = preview::preview_file(&put("long.txt", long.as_bytes()), Some(1024)).unwrap();
    assert!(cut.truncated && cut.text.as_deref().unwrap().chars().all(|c| c == '中'));
    assert!(cut.text.unwrap().len() <= 1024);
    let png = preview::preview_file(&put("p.png", &png_bytes(3, 2)), None).unwrap();
    assert_eq!((png.kind.as_str(), png.mime.as_deref()), ("image", Some("image/png")));
    assert_eq!(preview::preview_file(&put("d.pdf", b"%PDF-1.7\n..."), None).unwrap().kind, "pdf");
    let blob = preview::preview_file(&put("x.bin", &[0, 1, 2, 3, 255]), None).unwrap();
    assert_eq!((blob.kind.as_str(), blob.text), ("other", None));
    assert_eq!(preview::preview_file(dir.join("none").to_str().unwrap(), None).unwrap_err().kind, ErrorKind::NotFound);
    std::fs::remove_dir_all(&dir).ok();
}

// ---- images -------------------------------------------------------------------------------------

fn png_bytes(w: u32, h: u32) -> Vec<u8> {
    let img = image::tests_support::solid(w, h, [200, 30, 30, 255]);
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), ::image::ImageFormat::Png).unwrap();
    out
}

fn jpeg_bytes(w: u32, h: u32) -> Vec<u8> {
    let img = image::tests_support::solid(w, h, [10, 120, 200, 255]);
    let mut out = Vec::new();
    ::image::DynamicImage::ImageRgb8(img.to_rgb8()).write_to(&mut Cursor::new(&mut out), ::image::ImageFormat::Jpeg).unwrap();
    out
}

#[test]
fn formats_are_told_by_the_header_not_the_name() {
    assert_eq!(image::detect_format(&png_bytes(2, 2)), "png");
    assert_eq!(image::detect_format(&jpeg_bytes(4, 4)), "jpeg");
    assert_eq!(image::detect_format(b"GIF89a\x01\x00\x01\x00"), "gif");
    assert_eq!(image::detect_format(b"RIFF\x24\0\0\0WEBPVP8 "), "webp");
    assert_eq!(image::detect_format(b"8BPS\0\x01\0\0\0\0\0\0\0\x03\0\0\x01\x00\0\0\x02\x00"), "psd");
    assert_eq!(image::detect_format(b"<?xml version=\"1.0\"?>\n<svg width=\"10\" height=\"5\"></svg>"), "svg");
    assert_eq!(image::detect_format(b"just text"), "unknown");
    assert_eq!(image::format_of_name("a/B.JPG"), Some("jpeg"));
    assert_eq!(image::format_of_name("noext"), None);

    // A JPEG saved under a .png name.
    let side = image::describe("logo.png", &jpeg_bytes(8, 6)).unwrap();
    assert_eq!((side.format.as_str(), side.name_format.as_deref(), side.format_mismatch), ("jpeg", Some("png"), true));
    assert_eq!((side.width, side.height), (Some(8), Some(6)));
    let fine = image::describe("logo.png", &png_bytes(8, 6)).unwrap();
    assert!(!fine.format_mismatch && fine.previewable && !fine.resized && fine.base64.is_some());
}

#[test]
fn sizes_come_from_the_header_also_for_formats_that_are_not_shown() {
    let mut psd = b"8BPS\0\x01\0\0\0\0\0\0\0\x03".to_vec();
    psd.extend_from_slice(&600u32.to_be_bytes());
    psd.extend_from_slice(&800u32.to_be_bytes());
    psd.extend_from_slice(&[0; 16]);
    let side = image::describe("art.psd", &psd).unwrap();
    assert_eq!((side.width, side.height, side.previewable, side.base64.is_some()), (Some(800), Some(600), false, false));
    let svg = image::describe("i.svg", b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 12\"><rect/></svg>").unwrap();
    assert_eq!((svg.width, svg.height, svg.previewable, svg.mime.as_deref()), (Some(24), Some(12), true, Some("image/svg+xml")));
    let svg2 = image::describe("i.svg", b"<svg width=\"100px\" height='40'></svg>").unwrap();
    assert_eq!((svg2.width, svg2.height), (Some(100), Some(40)));
}

#[test]
fn very_large_images_come_back_smaller_and_marked() {
    let wide = png_bytes(5000, 10);
    let side = image::describe("wide.png", &wide).unwrap();
    assert!(side.resized);
    assert_eq!((side.width, side.height), (Some(5000), Some(10)), "the real size stays");
    assert_eq!(side.shown_width, Some(4096));
    assert!(side.shown_height.unwrap() >= 1 && side.shown_height.unwrap() <= 10);
    assert_eq!(side.size, wide.len() as u64);
    let shown = decode_b64(side.base64.as_deref().unwrap());
    assert_eq!(::image::load_from_memory(&shown).unwrap().width(), 4096);
    // A big JPEG stays a JPEG.
    let tall = image::describe("t.jpg", &jpeg_bytes(30, 4200)).unwrap();
    assert!(tall.resized && tall.mime.as_deref() == Some("image/jpeg") && tall.shown_height == Some(4096));
    // At the limit: not touched.
    assert!(!image::describe("ok.png", &png_bytes(4096, 4)).unwrap().resized);
}

fn decode_b64(text: &str) -> Vec<u8> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let bytes: Vec<u8> = text.bytes().filter(|b| *b != b'=').collect();
    let mut out = Vec::new();
    for chunk in bytes.chunks(4) {
        let mut n = 0u32;
        for (i, c) in chunk.iter().enumerate() {
            n |= u32::from(val(*c)) << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    out
}

#[test]
fn a_missing_side_is_absent_and_a_format_change_is_noticed() {
    let v = image::assemble("n.png", None, Some(png_bytes(3, 3))).unwrap();
    assert!(!v.left.present && v.right.present && !v.formats_differ);
    let v = image::assemble("n.png", Some(png_bytes(3, 3)), Some(jpeg_bytes(3, 3))).unwrap();
    assert!(v.formats_differ && v.right.format_mismatch && !v.left.format_mismatch);
}

#[test]
fn sources_are_read_from_json() {
    let s: Vec<Source> = serde_json::from_str(r#"["WORKING", "base", 12, "r7", {"url": "file:///r/a.png", "rev": 3}, {"url": "file:///r/b.png"}]"#).unwrap();
    assert_eq!(
        s,
        vec![
            Source::Working,
            Source::Base,
            Source::Revision(12),
            Source::Revision(7),
            Source::Url { url: "file:///r/a.png".into(), rev: Some(3) },
            Source::Url { url: "file:///r/b.png".into(), rev: None },
        ]
    );
    assert!(serde_json::from_str::<Source>("\"nonsense\"").is_err());
}

#[tokio::test]
async fn both_sides_of_an_image_from_the_working_copy_base_a_revision_and_a_url() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.checkout("wc");
    let put = |name: &str, bytes: &[u8]| std::fs::write(Path::new(&wc).join(name), bytes).unwrap();
    put("logo.png", &png_bytes(10, 8));
    svn(&["add", "logo.png"], Path::new(&wc));
    svn(&["commit", "-m", "add logo"], Path::new(&wc));
    put("logo.png", &png_bytes(20, 16));
    svn(&["commit", "-m", "bigger logo"], Path::new(&wc));
    // The working copy has a third version, and a JPEG under a .png name.
    put("logo.png", &png_bytes(30, 24));
    put("new.png", &jpeg_bytes(5, 5));
    svn(&["add", "new.png"], Path::new(&wc));
    let (ctx, _rx) = Ctx::for_test(fx.env.config_dir.clone());
    let call = |target: &str, l: Source, r: Source| {
        let ctx = ctx.clone();
        let wc = wc.clone();
        let target = target.to_string();
        async move { super::cmds::image_versions(&ctx, Some(wc), Some(target), l, r, None).await }
    };

    let v = call("logo.png", Source::Base, Source::Working).await.unwrap();
    assert_eq!((v.left.width, v.left.height), (Some(20), Some(16)));
    assert_eq!((v.right.width, v.right.height), (Some(30), Some(24)));
    assert_eq!(v.name, "logo.png");
    let v = call("logo.png", Source::Revision(1), Source::Revision(2)).await.unwrap();
    assert_eq!((v.left.width, v.right.width), (Some(10), Some(20)));
    // A revision where the file did not exist yet (r0 is the empty repository).
    let missing = call("logo.png", Source::Revision(0), Source::Revision(1)).await.unwrap();
    assert!(!missing.left.present && missing.right.present);
    // A new file: no base.
    let new = call("new.png", Source::Base, Source::Working).await.unwrap();
    assert!(!new.left.present && new.right.format_mismatch && new.right.format == "jpeg");
    // Straight from the repository.
    let url = format!("{}/logo.png", fx.url);
    let by_url = super::cmds::image_versions(
        &ctx,
        None,
        None,
        Source::Url { url: url.clone(), rev: Some(1) },
        Source::Url { url, rev: None },
        None,
    )
    .await
    .unwrap();
    assert_eq!((by_url.left.width, by_url.right.width), (Some(10), Some(20)));
    assert_eq!(by_url.name, "logo.png");
    // A file that is not in the working copy at all.
    let gone = call("ghost.png", Source::Working, Source::Working).await.unwrap();
    assert!(!gone.left.present && !gone.right.present);
    // A path that leaves the working copy is refused.
    assert!(call("../x.png", Source::Working, Source::Working).await.is_err());
}

// ---- timeline -----------------------------------------------------------------------------------

type ChangedPath<'a> = (&'a str, &'a str, Option<(&'a str, u64)>);

fn log_entry(rev: u64, paths: &[ChangedPath]) -> SvnLogEntry {
    SvnLogEntry {
        revision: rev,
        author: "ann".into(),
        date: "2026-12-01T10:00:00.000000Z".into(),
        message: "first line\nsecond".into(),
        changed_paths: paths
            .iter()
            .map(|(p, a, c)| SvnLogPath {
                path: p.to_string(),
                action: a.to_string(),
                kind: "file".into(),
                copyfrom_path: c.map(|c| c.0.to_string()),
                copyfrom_rev: c.map(|c| c.1),
            })
            .collect(),
    }
}

#[test]
fn a_commit_is_read_as_add_modify_rename_copy_or_delete() {
    let (p, next) = timeline::step("/trunk/a.txt", &log_entry(5, &[("/trunk/a.txt", "M", None), ("/trunk/other.txt", "M", None)]));
    assert_eq!((p.action.as_str(), next.as_str(), p.message.as_str()), ("modify", "/trunk/a.txt", "first line"));
    assert_eq!(timeline::step("/trunk/a.txt", &log_entry(1, &[("/trunk/a.txt", "A", None)])).0.action, "add");
    assert_eq!(timeline::step("/trunk/a.txt", &log_entry(9, &[("/trunk/a.txt", "D", None)])).0.action, "delete");
    // A move: added with a source that is deleted in the same commit.
    let (p, next) = timeline::step("/trunk/b.txt", &log_entry(3, &[("/trunk/a.txt", "D", None), ("/trunk/b.txt", "A", Some(("/trunk/a.txt", 2)))]));
    assert_eq!((p.action.as_str(), next.as_str(), p.old_path.as_deref()), ("rename", "/trunk/a.txt", Some("/trunk/a.txt")));
    // A copy: the source stays.
    let (p, next) = timeline::step("/branches/r/b.txt", &log_entry(5, &[("/branches/r/b.txt", "A", Some(("/trunk/b.txt", 4)))]));
    assert_eq!((p.action.as_str(), next.as_str()), ("copy", "/trunk/b.txt"));
    assert_eq!(p.copy_from, Some(timeline::CopyFrom { path: "/trunk/b.txt".into(), rev: 4 }));
    // The folder above was renamed.
    let (p, next) = timeline::step("/new/dir/f.txt", &log_entry(6, &[("/old", "D", None), ("/new", "A", Some(("/old", 5)))]));
    assert_eq!((p.action.as_str(), next.as_str()), ("rename", "/old/dir/f.txt"));
    // A property change of the folder above does not touch the file lane (the commit is a plain change).
    let (p, _) = timeline::step("/trunk/d/f.txt", &log_entry(7, &[("/trunk/d", "M", None)]));
    assert_eq!(p.action, "modify");
    // The folder above was deleted.
    assert_eq!(timeline::step("/trunk/d/f.txt", &log_entry(8, &[("/trunk/d", "D", None)])).0.action, "delete");
}

fn spec(path: &str) -> TargetRaw {
    TargetRaw(TargetSpec { path: Some(path.into()), ..TargetSpec::default() })
}

fn revs(lane: &timeline::Lane) -> Vec<u64> {
    lane.points.iter().map(|p| p.rev).collect()
}

/// r1 add trunk/a.txt, r2 change it, r3 rename to b.txt, r4 change, r5 copy to a branch, r6 rename the
/// branch folder. Returns the working copy.
fn history_repo(fx: &Fixture) -> String {
    let wc = fx.seeded("w", &[("trunk/a.txt", "1\n")]);
    let p = Path::new(&wc);
    write(&wc, "trunk/a.txt", "2\n");
    svn(&["commit", "-m", "change a"], p);
    svn(&["move", "trunk/a.txt", "trunk/b.txt"], p);
    svn(&["commit", "-m", "rename a to b"], p);
    write(&wc, "trunk/b.txt", "3\n");
    svn(&["commit", "-m", "change b\nwith a body"], p);
    svn(&["copy", "--parents", "trunk/b.txt", "branches/rel/b.txt"], p);
    svn(&["commit", "-m", "branch rel"], p);
    svn(&["move", "branches/rel", "branches/rel2"], p);
    svn(&["commit", "-m", "rename the branch"], p);
    svn(&["update"], p);
    wc
}

#[tokio::test]
async fn a_lane_follows_renames_and_copies_and_pages_back() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = history_repo(&fx);
    let (ctx, _rx) = Ctx::for_test(fx.env.config_dir.clone());

    // The renamed file: its history goes on under the old name.
    let result = super::cmds::timeline(&ctx, Some(wc.clone()), vec![spec("trunk/b.txt")], None, None, None).await.unwrap();
    let lane = &result.lanes[0];
    assert_eq!(lane.error, None);
    assert_eq!(revs(lane), vec![4, 3, 2, 1]);
    assert_eq!(lane.points[0].action, "modify");
    assert_eq!(lane.points[0].message, "change b");
    assert_eq!((lane.points[1].action.as_str(), lane.points[1].path.as_str()), ("rename", "/trunk/b.txt"));
    assert_eq!(lane.points[2].path, "/trunk/a.txt");
    assert_eq!(lane.points[3].action, "add");
    assert_eq!(lane.renames, vec![timeline::RenameRef { rev: 3, old_path: "/trunk/a.txt".into(), new_path: "/trunk/b.txt".into() }]);
    assert!(!lane.has_more && !lane.from_cache && lane.copies.is_empty() && lane.deletions.is_empty());
    assert!(!lane.points[0].author.is_empty());
    assert_eq!(lane.kind, "file");

    // Paging: two at a time, then continue with what the lane says.
    let first = super::cmds::timeline(&ctx, Some(wc.clone()), vec![spec("trunk/b.txt")], Some(2), None, None).await.unwrap();
    let l1 = &first.lanes[0];
    assert_eq!(revs(l1), vec![4, 3]);
    assert!(l1.has_more);
    assert_eq!((l1.next_before, l1.next_path.as_deref(), l1.next_peg), (Some(3), Some("/trunk/a.txt"), Some(2)));
    let next = TargetRaw(TargetSpec { path: Some("trunk/b.txt".into()), before_path: l1.next_path.clone(), peg: l1.next_peg, ..TargetSpec::default() });
    let second = super::cmds::timeline(&ctx, Some(wc.clone()), vec![next], Some(2), l1.next_before, None).await.unwrap();
    let l2 = &second.lanes[0];
    assert_eq!(revs(l2), vec![2, 1]);
    assert!(!l2.has_more, "{l2:?}");

    // Two lanes at once, one of them an address: the branch file shows the copy, then the old history.
    let branch_url = format!("{}/branches/rel2/b.txt", fx.url);
    let two = super::cmds::timeline(&ctx, Some(wc.clone()), vec![spec("trunk/b.txt"), TargetRaw(TargetSpec { url: Some(branch_url), ..TargetSpec::default() })], None, None, None)
        .await
        .unwrap();
    assert_eq!(two.lanes.len(), 2);
    let branch = &two.lanes[1];
    assert_eq!(branch.error, None, "{branch:?}");
    assert_eq!(revs(branch), vec![6, 5, 4, 3, 2, 1]);
    assert_eq!(branch.points[0].action, "rename", "the folder was renamed in r6");
    assert_eq!(branch.points[0].old_path.as_deref(), Some("/branches/rel/b.txt"));
    assert_eq!(branch.points[1].action, "copy");
    assert_eq!(branch.copies, vec![timeline::CopyRef { rev: 5, path: "/branches/rel/b.txt".into(), from_path: "/trunk/b.txt".into(), from_rev: 4 }]);
    assert_eq!(branch.points[2].path, "/trunk/b.txt");

    // A path that is not in the repository is reported on its lane, the call still works.
    let ghost = super::cmds::timeline(&ctx, Some(wc.clone()), vec![spec("trunk/b.txt"), spec("trunk/never.txt")], None, None, None).await.unwrap();
    assert_eq!(ghost.lanes[0].points.len(), 4);
    assert!(ghost.lanes[1].error.is_some() && ghost.lanes[1].points.is_empty());
    assert!(super::cmds::timeline(&ctx, Some(wc), vec![], None, None, None).await.is_err());
}

#[tokio::test]
async fn a_deleted_file_shows_its_deletion_and_the_commits_before() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = fx.seeded("w", &[("trunk/gone.txt", "1\n"), ("trunk/keep.txt", "k\n")]);
    let p = Path::new(&wc);
    write(&wc, "trunk/gone.txt", "2\n");
    svn(&["commit", "-m", "change"], p);
    svn(&["delete", "trunk/gone.txt"], p);
    svn(&["commit", "-m", "remove it"], p);
    let (ctx, _rx) = Ctx::for_test(fx.env.config_dir.clone());
    // The address at the revision where it still existed (r2); r3 deleted it.
    let at_2 = TargetRaw(TargetSpec { url: Some(format!("{}/trunk/gone.txt", fx.url)), peg: Some(2), ..TargetSpec::default() });
    let lane = &super::cmds::timeline(&ctx, None, vec![at_2], None, None, None).await.unwrap().lanes[0];
    assert_eq!(revs(lane), vec![2, 1]);
    // The folder lane shows the delete of a file below it as a change of the folder.
    let dir = TargetRaw(TargetSpec { url: Some(format!("{}/trunk", fx.url)), ..TargetSpec::default() });
    let dir_lane = &super::cmds::timeline(&ctx, None, vec![dir], None, None, None).await.unwrap().lanes[0];
    assert_eq!(revs(dir_lane), vec![3, 2, 1]);
    assert_eq!(dir_lane.kind, "dir");
}

#[tokio::test]
async fn the_history_cache_gives_the_same_lane_and_the_newest_commits_come_from_the_server() {
    if !tools_available() {
        return;
    }
    let fx = Fixture::new();
    let wc = history_repo(&fx);
    let (ctx, _rx) = Ctx::for_test(fx.env.config_dir.clone());
    let from_server = super::cmds::timeline(&ctx, Some(wc.clone()), vec![spec("trunk/b.txt")], None, None, None).await.unwrap().lanes.remove(0);
    assert!(!from_server.from_cache);

    // Fill the cache up to r5 only: that is not "complete" yet for r6, but it is for what it saw.
    let info = crate::svn::operations::info(&wc).await.unwrap();
    let repo = crate::access::history::RepoRef { uuid: info.uuid.clone(), root: info.repository_root.clone(), url: info.url.clone() };
    let cancel = crate::access::history::cancel_handle();
    crate::access::history::sync(&fx.env.config_dir, &repo, 5, &none(), crate::access::history::SyncOptions::new(crate::access::history::SyncMode::Fill), &cancel, |_| {}).await.unwrap();
    // r6 is newer than the cache: it comes from the server, the rest from the cache. (r6 only touches the branch.)
    let mixed = super::cmds::timeline(&ctx, Some(wc.clone()), vec![spec("trunk/b.txt")], None, None, None).await.unwrap().lanes.remove(0);
    assert!(mixed.from_cache && !mixed.cache_stale);
    assert_eq!(mixed.points, from_server.points);
    assert_eq!(mixed.renames, from_server.renames);

    // Fully filled: the same, the branch lane included, and paging works from the cache too.
    let cancel = crate::access::history::cancel_handle();
    crate::access::history::sync(&fx.env.config_dir, &repo, 6, &none(), crate::access::history::SyncOptions::new(crate::access::history::SyncMode::Fill), &cancel, |_| {}).await.unwrap();
    let branch = TargetRaw(TargetSpec { url: Some(format!("{}/branches/rel2/b.txt", fx.url)), ..TargetSpec::default() });
    let cached = super::cmds::timeline(&ctx, Some(wc.clone()), vec![spec("trunk/b.txt"), branch.clone()], None, None, None).await.unwrap();
    assert!(cached.lanes.iter().all(|l| l.from_cache));
    assert_eq!(cached.lanes[0].points, from_server.points);
    assert_eq!(revs(&cached.lanes[1]), vec![6, 5, 4, 3, 2, 1]);
    let paged = super::cmds::timeline(&ctx, Some(wc.clone()), vec![spec("trunk/b.txt")], Some(2), None, None).await.unwrap();
    let l = &paged.lanes[0];
    assert_eq!((revs(l), l.has_more, l.next_path.as_deref(), l.next_peg), (vec![4, 3], true, Some("/trunk/a.txt"), Some(2)));
    let next = TargetRaw(TargetSpec { path: Some("trunk/b.txt".into()), before_path: l.next_path.clone(), peg: l.next_peg, ..TargetSpec::default() });
    let rest = super::cmds::timeline(&ctx, Some(wc), vec![next], Some(5), l.next_before, None).await.unwrap();
    assert_eq!((revs(&rest.lanes[0]), rest.lanes[0].has_more), (vec![2, 1], false));
}
