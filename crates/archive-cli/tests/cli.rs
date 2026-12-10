use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn run(args: &[&str], cwd: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tzip")).args(args).current_dir(cwd).output().unwrap()
}

fn ok(args: &[&str], cwd: &Path) -> String {
    let o = run(args, cwd);
    assert!(o.status.success(), "{args:?} failed: {}\n{}", String::from_utf8_lossy(&o.stderr), String::from_utf8_lossy(&o.stdout));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn setup(root: &Path) {
    fs::create_dir_all(root.join("data/docs")).unwrap();
    fs::create_dir_all(root.join("data/Ảnh")).unwrap();
    fs::write(root.join("data/docs/a.txt"), "alpha").unwrap();
    fs::write(root.join("data/docs/b.txt"), "beta").unwrap();
    fs::write(root.join("data/Ảnh/tiếng việt.txt"), "xin chào").unwrap();
    fs::write(root.join("data/root.bin"), vec![7u8; 100_000]).unwrap();
}

#[test]
fn create_list_test_extract_for_each_format() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    setup(r);
    for (fmt, name) in [
        ("zip", "b.zip"),
        ("tzip", "b.tzip"),
        ("tar", "b.tar"),
        ("tar.gz", "b.tar.gz"),
        ("tar.bz2", "b.tar.bz2"),
        ("tar.xz", "b.tar.xz"),
        ("tar.zst", "b.tar.zst"),
    ] {
        ok(&["create", "--format", fmt, "--output", name, "data"], r);
        let listing = ok(&["list", name], r);
        assert!(listing.contains("data/docs/a.txt"), "{fmt}: {listing}");
        assert!(listing.contains("tiếng việt.txt"));
        assert!(ok(&["test", name], r).contains("OK"));
        let out = format!("out-{fmt}");
        ok(&["extract", name, "--output", &out], r);
        assert_eq!(fs::read_to_string(r.join(&out).join("data/docs/a.txt")).unwrap(), "alpha");
        assert_eq!(fs::read_to_string(r.join(&out).join("data/Ảnh/tiếng việt.txt")).unwrap(), "xin chào");
    }
}

#[test]
fn create_infers_format_from_extension() {
    let tmp = tempfile::tempdir().unwrap();
    setup(tmp.path());
    ok(&["create", "-o", "x.tgz", "data"], tmp.path());
    assert!(ok(&["list", "x.tgz"], tmp.path()).contains("tar.gz"));
}

#[test]
fn default_never_overwrites() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    setup(r);
    ok(&["create", "-o", "a.zip", "data"], r);
    let again = run(&["create", "-o", "a.zip", "data"], r);
    assert_eq!(again.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&again.stderr).contains("already exists"));
    ok(&["create", "-o", "a.zip", "--overwrite", "data"], r);

    ok(&["extract", "a.zip", "-o", "out"], r);
    fs::write(r.join("out/data/docs/a.txt"), "local edit").unwrap();
    ok(&["extract", "a.zip", "-o", "out"], r);
    assert_eq!(fs::read_to_string(r.join("out/data/docs/a.txt")).unwrap(), "local edit");
    ok(&["extract", "a.zip", "-o", "out", "--on-conflict", "rename"], r);
    assert_eq!(fs::read_to_string(r.join("out/data/docs/a (1).txt")).unwrap(), "alpha");
    ok(&["extract", "a.zip", "-o", "out", "--overwrite"], r);
    assert_eq!(fs::read_to_string(r.join("out/data/docs/a.txt")).unwrap(), "alpha");
}

#[test]
fn include_patterns_and_json_output() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    setup(r);
    ok(&["create", "-o", "a.zip", "--no-root-dir", "data"], r);
    ok(&["extract", "a.zip", "-o", "partial", "--include", "docs/*"], r);
    assert!(r.join("partial/docs/a.txt").exists());
    assert!(!r.join("partial/root.bin").exists());

    let out = ok(&["--json", "list", "a.zip"], r);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["format"], "zip");
    assert_eq!(v["file_count"], 4);
    let out = ok(&["--json", "extract", "a.zip", "-o", "j"], r);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["files"], 4);
}

#[test]
fn compress_and_decompress_streams() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    fs::write(r.join("report.log"), "line\n".repeat(10_000)).unwrap();
    for fmt in ["gz", "bz2", "xz", "zst"] {
        ok(&["compress", "--format", fmt, "--input", "report.log", "--output", &format!("report.log.{fmt}")], r);
        let back = format!("back-{fmt}.log");
        ok(&["decompress", &format!("report.log.{fmt}"), "--output", &back], r);
        assert_eq!(fs::read(r.join(&back)).unwrap(), fs::read(r.join("report.log")).unwrap());
    }
    let again = run(&["compress", "--format", "gz", "--input", "report.log", "--output", "report.log.gz"], r);
    assert_eq!(again.status.code(), Some(1));
    fs::remove_file(r.join("report.log")).unwrap();
    ok(&["decompress", "report.log.gz"], r);
    assert!(r.join("report.log").exists());
}

#[test]
fn damaged_archive_exit_code() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    setup(r);
    ok(&["create", "-o", "a.tar.gz", "data"], r);
    let bytes = fs::read(r.join("a.tar.gz")).unwrap();
    fs::write(r.join("cut.tar.gz"), &bytes[..bytes.len() / 2]).unwrap();
    let o = run(&["test", "cut.tar.gz"], r);
    assert_eq!(o.status.code(), Some(4), "{}", String::from_utf8_lossy(&o.stderr));
    let o = run(&["test", "missing.zip"], r);
    assert_eq!(o.status.code(), Some(1));
    let o = run(&["bogus-command"], r);
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn password_via_environment_variable() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    setup(r);
    let bin = env!("CARGO_BIN_EXE_tzip");
    let st = Command::new(bin)
        .args(["create", "-o", "s.zip", "--password-env", "ARCH_PW", "data"])
        .env("ARCH_PW", "s3cret")
        .current_dir(r)
        .status()
        .unwrap();
    assert!(st.success());
    let o = run(&["extract", "s.zip", "-o", "nopw"], r);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("password"));
    let o = Command::new(bin)
        .args(["extract", "s.zip", "-o", "withpw", "--password-env", "ARCH_PW"])
        .env("ARCH_PW", "wrong")
        .current_dir(r)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    let st = Command::new(bin)
        .args(["extract", "s.zip", "-o", "withpw", "--password-env", "ARCH_PW"])
        .env("ARCH_PW", "s3cret")
        .current_dir(r)
        .status()
        .unwrap();
    assert!(st.success());
    assert_eq!(fs::read_to_string(r.join("withpw/data/docs/a.txt")).unwrap(), "alpha");
}

#[test]
fn help_and_version() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(ok(&["--help"], tmp.path()).contains("create"));
    assert!(ok(&["--version"], tmp.path()).contains("tzip"));
    let formats = ok(&["formats"], tmp.path());
    assert!(formats.contains("tar.zst") && formats.contains("tzip"));
}

#[test]
fn tzip_parallel_options_and_verification() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    setup(r);
    let out = ok(&["create", "-o", "p.tzip", "--threads", "3", "--block-size", "64K", "data"], r);
    assert!(out.contains("Created") && out.contains("Verified"), "{out}");
    assert!(ok(&["list", "p.tzip"], r).contains("data/docs/b.txt"));
    assert!(ok(&["test", "p.tzip", "--threads", "2"], r).contains("OK"));
    ok(&["extract", "p.tzip", "-o", "px", "--threads", "1"], r);
    assert_eq!(fs::read_to_string(r.join("px/data/docs/b.txt")).unwrap(), "beta");
    let bad = run(&["create", "-o", "q.tzip", "--block-size", "1000", "data"], r);
    assert_eq!(bad.status.code(), Some(1));
    ok(&["create", "-o", "n.tzip", "--no-verify", "data"], r);
    let json = ok(&["--json", "create", "-o", "j.tzip", "--overwrite", "data"], r);
    assert!(json.contains("\"verified\": true") && json.contains("\"threads_used\""), "{json}");
}

#[test]
fn tzip_damage_exit_code_and_encrypted_flow() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    setup(r);
    ok(&["create", "-o", "a.tzip", "--block-size", "64K", "data"], r);
    let mut bytes = fs::read(r.join("a.tzip")).unwrap();
    bytes[108 + 32 + 20] ^= 0xff;
    fs::write(r.join("bad.tzip"), &bytes).unwrap();
    assert_eq!(run(&["test", "bad.tzip"], r).status.code(), Some(4));
    bytes.truncate(bytes.len() - 5);
    fs::write(r.join("cut.tzip"), &bytes).unwrap();
    assert_eq!(run(&["test", "cut.tzip"], r).status.code(), Some(4));

    let bin = env!("CARGO_BIN_EXE_tzip");
    let with = |args: &[&str], pw: &str| Command::new(bin).args(args).env("ARCH_PW", pw).current_dir(r).output().unwrap();
    assert!(with(&["create", "-o", "s.tzip", "--password-env", "ARCH_PW", "data"], "s3cret").status.success());
    let o = run(&["list", "s.tzip"], r);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("password"));
    assert_eq!(with(&["extract", "s.tzip", "-o", "w", "--password-env", "ARCH_PW"], "wrong").status.code(), Some(1));
    let listing = with(&["list", "s.tzip", "--password-env", "ARCH_PW"], "s3cret");
    assert!(String::from_utf8_lossy(&listing.stdout).contains("data/docs/a.txt"));
    assert!(with(&["extract", "s.tzip", "-o", "w", "--password-env", "ARCH_PW"], "s3cret").status.success());
    assert_eq!(fs::read_to_string(r.join("w/data/docs/a.txt")).unwrap(), "alpha");
}

#[test]
fn path_status_reports_without_changing_anything() {
    let tmp = tempfile::tempdir().unwrap();
    let json = ok(&["--json", "path", "status"], tmp.path());
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert!(v["bundled_cli"].is_string(), "{json}");
    assert!(v["registered"].is_boolean() && v["opted_out"].is_boolean(), "{json}");
}

#[cfg(unix)]
#[test]
fn path_install_and_uninstall_in_a_private_home() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let path_cmd = |action: &str| {
        let o = Command::new(env!("CARGO_BIN_EXE_tzip"))
            .args(["--json", "path", action])
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env("XDG_DATA_HOME", home.join(".local/share"))
            .env_remove("APPIMAGE")
            .output()
            .unwrap();
        assert!(o.status.success(), "{action}: {}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice::<serde_json::Value>(&o.stdout).unwrap()
    };
    let installed = path_cmd("install");
    let link = home.join(".local/bin/tzip");
    match installed["outcome"].as_str().unwrap() {
        "registered" => {
            assert_eq!(fs::read_link(&link).unwrap(), Path::new(env!("CARGO_BIN_EXE_tzip")));
            assert_eq!(path_cmd("install")["outcome"], "unchanged");
            assert_eq!(path_cmd("uninstall")["outcome"], "removed");
            assert!(fs::symlink_metadata(&link).is_err());
            assert!(home.join(".config/tzip/cli-path-disabled").exists());
        }
        other => assert_eq!(other, "skipped_system_package", "{installed}"),
    }
}

#[test]
fn volumes_can_be_created_listed_tested_and_extracted() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    setup(r);
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let noise: Vec<u8> = (0..300_000)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect();
    fs::write(r.join("data/noise.bin"), noise).unwrap();
    for (args, first, middle) in [
        (vec!["create", "-o", "v.tar.gz", "-v", "100K", "data"], "v.tar.gz.001", "v.tar.gz.002"),
        (vec!["create", "-o", "v.zip", "--volume-size", "100K", "--volume-style", "zip", "data"], "v.z01", "v.z02"),
    ] {
        let out = ok(&args, r);
        assert!(out.contains("volumes"), "{out}");
        assert!(r.join(first).is_file() && r.join(middle).is_file());
        assert!(ok(&["list", middle], r).contains("data/docs/a.txt"));
        assert!(ok(&["test", first], r).contains("OK"));
        let dest = format!("out-{first}");
        ok(&["extract", middle, "--output", &dest], r);
        assert_eq!(fs::read_to_string(r.join(&dest).join("data/docs/a.txt")).unwrap(), "alpha");
        assert_eq!(fs::read(r.join(&dest).join("data/noise.bin")).unwrap().len(), 300_000);
    }
    let json = ok(&["--json", "create", "-o", "j.tar", "-v", "100K", "data"], r);
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert!(v["volumes"].as_array().unwrap().len() > 1);

    let bad = run(&["create", "-o", "bad.zip", "-v", "10", "data"], r);
    assert_eq!(bad.status.code(), Some(1));
    let bad = run(&["create", "-o", "bad.tzip", "-v", "100K", "--volume-style", "zip", "data"], r);
    assert_eq!(bad.status.code(), Some(1));

    fs::remove_file(r.join("v.tar.gz.002")).unwrap();
    let missing = run(&["list", "v.tar.gz.001"], r);
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("v.tar.gz.002"));
}
