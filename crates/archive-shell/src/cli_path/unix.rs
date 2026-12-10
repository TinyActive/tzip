//! macOS and Linux (AppImage, portable): `~/.local/bin/tzip` plus a marked `PATH` block in the shell profile.
//!
//! * The link points at the program inside the application (macOS: `TZip.app/Contents/MacOS/tzip`). For an AppImage the
//!   program is copied to `~/.local/share/tzip/bin/tzip` first, because the AppImage mount point is temporary.
//! * A `tzip` that TZip did not create (for example the PyPI package of the same name) is never replaced without `force`.
//! * When `/usr/bin/tzip` exists (deb/rpm) nothing is touched.

use super::{profile, CliPathOutcome, CliPathReport};
use crate::{Result, ShellError};
use std::fs;
use std::io;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};

pub(super) struct Env {
    pub home: PathBuf,
    /// Where the AppImage copy of the program lives.
    pub data_dir: PathBuf,
    pub system_cli: PathBuf,
    pub path_env: String,
    /// Copy the program instead of linking to it (AppImage).
    pub copy: bool,
    pub macos: bool,
}

impl Env {
    fn real(cli: &Path) -> Result<Env> {
        let home = std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| ShellError::Unsupported("HOME is not set".into()))?;
        let data_home =
            std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| home.join(".local/share"));
        let temporary = |c: std::path::Component| {
            let name = c.as_os_str().to_string_lossy();
            name.starts_with(".mount_") || name.starts_with("appimage_extracted_")
        };
        let in_appimage = std::env::var_os("APPIMAGE").is_some() || cli.components().any(temporary);
        Ok(Env {
            data_dir: data_home.join("tzip/bin"),
            home,
            system_cli: PathBuf::from("/usr/bin/tzip"),
            path_env: std::env::var("PATH").unwrap_or_default(),
            copy: in_appimage,
            macos: cfg!(target_os = "macos"),
        })
    }

    fn bin_dir(&self) -> PathBuf {
        self.home.join(".local/bin")
    }

    fn link(&self) -> PathBuf {
        self.bin_dir().join("tzip")
    }

    fn path_has_bin_dir(&self) -> bool {
        let bin = self.bin_dir();
        self.path_env.split(':').any(|p| !p.is_empty() && Path::new(p) == bin)
    }

    /// Profile files that receive the `PATH` block: the login profile of the platform's default shell (created if
    /// missing) plus other login profiles that already exist.
    fn profile_targets(&self) -> Vec<PathBuf> {
        let primary = self.home.join(if self.macos { ".zprofile" } else { ".profile" });
        let mut v = vec![primary.clone()];
        v.extend([".zprofile", ".bash_profile"].iter().map(|n| self.home.join(n)).filter(|p| *p != primary && p.exists()));
        v
    }

    fn profile_candidates(&self) -> Vec<PathBuf> {
        [".profile", ".zprofile", ".bash_profile"].iter().map(|n| self.home.join(n)).filter(|p| p.exists()).collect()
    }
}

fn io_err(context: String, e: io::Error) -> ShellError {
    ShellError::io(context, e)
}

/// File that remembers where the link created by TZip points, so a CLI-only install (no `tzip-desktop` beside it) is
/// still recognised as ours later.
fn record_path(env: &Env) -> PathBuf {
    env.data_dir.parent().unwrap_or(&env.data_dir).join("cli-link")
}

fn recorded(env: &Env) -> Option<PathBuf> {
    fs::read_to_string(record_path(env)).ok().map(|s| PathBuf::from(s.trim()))
}

fn write_record(env: &Env, target: &Path) -> Result<()> {
    let path = record_path(env);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| io_err(format!("cannot create {}", dir.display()), e))?;
    }
    fs::write(&path, target.display().to_string()).map_err(|e| io_err(format!("cannot write {}", path.display()), e))
}

/// Whether a link target looks like a TZip installation (so replacing or removing it is safe).
fn is_ours(target: &Path, env: &Env) -> bool {
    target.starts_with(&env.data_dir)
        || recorded(env).is_some_and(|r| r == target)
        || (target.file_name().is_some_and(|n| n == "tzip")
            && (!target.exists() || target.parent().is_some_and(|p| p.join("tzip-desktop").exists())))
}

fn sync_copy(src: &Path, dest: &Path) -> Result<bool> {
    let data = fs::read(src).map_err(|e| io_err(format!("cannot read {}", src.display()), e))?;
    if fs::read(dest).is_ok_and(|old| old == data) {
        return Ok(false);
    }
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir).map_err(|e| io_err(format!("cannot create {}", dir.display()), e))?;
    }
    let tmp = dest.with_extension("tmp");
    let write = || -> io::Result<()> {
        fs::write(&tmp, &data)?;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))?;
        fs::rename(&tmp, dest)
    };
    write().map_err(|e| {
        let _ = fs::remove_file(&tmp);
        io_err(format!("cannot write {}", dest.display()), e)
    })?;
    Ok(true)
}

fn make_link(link: &Path, target: &Path) -> Result<()> {
    if let Some(dir) = link.parent() {
        fs::create_dir_all(dir).map_err(|e| io_err(format!("cannot create {}", dir.display()), e))?;
    }
    symlink(target, link).map_err(|e| io_err(format!("cannot link {} to {}", link.display(), target.display()), e))
}

fn ensure_link(env: &Env, target: &Path, force: bool) -> Result<bool> {
    let link = env.link();
    let conflict =
        || ShellError::Conflict(format!("{} already exists and was not created by TZip (use --force to replace it)", link.display()));
    match fs::symlink_metadata(&link) {
        Ok(meta) if meta.file_type().is_symlink() => {
            let current = fs::read_link(&link).map_err(|e| io_err(format!("cannot read {}", link.display()), e))?;
            if current == target {
                return Ok(false);
            }
            if !(force || !link.exists() || is_ours(&current, env)) {
                return Err(conflict());
            }
            fs::remove_file(&link).map_err(|e| io_err(format!("cannot replace {}", link.display()), e))?;
            make_link(&link, target)?;
            Ok(true)
        }
        Ok(_) if !force => Err(conflict()),
        Ok(_) => {
            fs::remove_file(&link).map_err(|e| io_err(format!("cannot replace {}", link.display()), e))?;
            make_link(&link, target)?;
            Ok(true)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            make_link(&link, target)?;
            Ok(true)
        }
        Err(e) => Err(io_err(format!("cannot inspect {}", link.display()), e)),
    }
}

fn write_profile(path: &Path, add: bool) -> Result<bool> {
    let old = match fs::read_to_string(path) {
        Ok(s) => Some(s),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(io_err(format!("cannot read {}", path.display()), e)),
    };
    let new = match (&old, add) {
        (_, true) => profile::with_block(old.as_deref().unwrap_or("")),
        (Some(s), false) => profile::without_block(s),
        (None, false) => return Ok(false),
    };
    if old.as_ref() == Some(&new) {
        return Ok(false);
    }
    let result = if !add && new.is_empty() { fs::remove_file(path) } else { fs::write(path, new) };
    result.map_err(|e| io_err(format!("cannot update {}", path.display()), e))?;
    Ok(true)
}

fn has_profile_block(env: &Env) -> bool {
    env.profile_candidates().iter().any(|p| fs::read_to_string(p).is_ok_and(|s| profile::has_block(&s)))
}

pub(super) fn install_in(env: &Env, cli: &Path, force: bool) -> Result<CliPathReport> {
    if env.system_cli.exists() {
        let msg = format!("tzip is provided by a system package ({})", env.system_cli.display());
        return Ok(CliPathReport::new(CliPathOutcome::SkippedSystemPackage, msg));
    }
    let mut changed = false;
    let target = if env.copy {
        let dest = env.data_dir.join("tzip");
        changed |= sync_copy(cli, &dest)?;
        dest
    } else {
        cli.to_path_buf()
    };
    changed |= ensure_link(env, &target, force)?;
    if recorded(env).as_deref() != Some(&target) {
        write_record(env, &target)?;
    }
    if !env.path_has_bin_dir() {
        for profile in env.profile_targets() {
            changed |= write_profile(&profile, true)?;
        }
    }
    let link = env.link();
    Ok(if changed {
        CliPathReport::new(
            CliPathOutcome::Registered,
            format!("{} -> {}; open a new terminal to use tzip", link.display(), target.display()),
        )
    } else {
        CliPathReport::new(CliPathOutcome::Unchanged, format!("{} is already set up", link.display()))
    })
}

pub(super) fn uninstall_in(env: &Env) -> Result<CliPathReport> {
    let mut changed = false;
    let link = env.link();
    if fs::symlink_metadata(&link).is_ok_and(|m| m.file_type().is_symlink()) {
        let current = fs::read_link(&link).map_err(|e| io_err(format!("cannot read {}", link.display()), e))?;
        if is_ours(&current, env) {
            fs::remove_file(&link).map_err(|e| io_err(format!("cannot remove {}", link.display()), e))?;
            changed = true;
        }
    }
    if changed {
        let _ = fs::remove_file(record_path(env));
    }
    let copy = env.data_dir.join("tzip");
    if copy.exists() {
        fs::remove_file(&copy).map_err(|e| io_err(format!("cannot remove {}", copy.display()), e))?;
        let _ = fs::remove_dir(&env.data_dir);
        let _ = fs::remove_dir(record_path(env).parent().unwrap_or(&env.data_dir));
        changed = true;
    }
    for profile in env.profile_candidates() {
        changed |= write_profile(&profile, false)?;
    }
    Ok(if changed {
        CliPathReport::new(CliPathOutcome::Removed, "the tzip command was removed from ~/.local/bin and the shell profile")
    } else {
        CliPathReport::new(CliPathOutcome::Unchanged, "the tzip command was not registered by TZip")
    })
}

pub(super) fn status_in(env: &Env) -> (bool, String) {
    if env.system_cli.exists() {
        return (true, format!("tzip is provided by a system package ({})", env.system_cli.display()));
    }
    let link = env.link();
    let link_ok = fs::symlink_metadata(&link).is_ok_and(|m| m.file_type().is_symlink()) && link.exists();
    match (link_ok, env.path_has_bin_dir() || has_profile_block(env)) {
        (true, true) => (true, format!("{} is set up and ~/.local/bin is on PATH", link.display())),
        (true, false) => (false, "~/.local/bin is not on PATH yet".into()),
        _ => (false, format!("{} is missing", link.display())),
    }
}

pub(super) fn install(cli: &Path, force: bool) -> Result<CliPathReport> {
    install_in(&Env::real(cli)?, cli, force)
}

pub(super) fn uninstall(app_exe: &Path) -> Result<CliPathReport> {
    uninstall_in(&Env::real(app_exe)?)
}

pub(super) fn status(cli: &Path) -> (bool, String) {
    match Env::real(cli) {
        Ok(env) => status_in(&env),
        Err(e) => (false, e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::TempDir;
    use super::*;

    struct Fixture {
        t: TempDir,
        env: Env,
        cli: PathBuf,
    }

    fn fixture(tag: &str, copy: bool, macos: bool) -> Fixture {
        let t = TempDir::new(tag);
        let home = t.0.join("home");
        fs::create_dir_all(&home).unwrap();
        let app = t.0.join("app/usr/bin");
        fs::create_dir_all(&app).unwrap();
        let cli = app.join("tzip");
        fs::write(&cli, b"cli-v1").unwrap();
        fs::write(app.join("tzip-desktop"), b"gui").unwrap();
        let env = Env {
            data_dir: home.join(".local/share/tzip/bin"),
            home,
            system_cli: t.0.join("no-system-package/tzip"),
            path_env: "/usr/bin:/bin".into(),
            copy,
            macos,
        };
        Fixture { t, env, cli }
    }

    fn read(p: &Path) -> String {
        fs::read_to_string(p).unwrap_or_default()
    }

    #[test]
    fn macos_style_link_and_profile() {
        let f = fixture("mac", false, true);
        let r = install_in(&f.env, &f.cli, false).unwrap();
        assert_eq!(r.outcome, CliPathOutcome::Registered);
        assert_eq!(fs::read_link(f.env.link()).unwrap(), f.cli);
        assert!(profile::has_block(&read(&f.env.home.join(".zprofile"))));
        assert!(!f.env.home.join(".profile").exists());
        assert_eq!(install_in(&f.env, &f.cli, false).unwrap().outcome, CliPathOutcome::Unchanged);
        assert_eq!(read(&f.env.home.join(".zprofile")).matches(profile::START).count(), 1);
        assert!(status_in(&f.env).0);
    }

    #[test]
    fn appimage_copies_the_program_and_follows_updates() {
        let f = fixture("appimage", true, false);
        fs::write(f.env.home.join(".bash_profile"), "export A=1\n").unwrap();
        assert_eq!(install_in(&f.env, &f.cli, false).unwrap().outcome, CliPathOutcome::Registered);
        let copy = f.env.data_dir.join("tzip");
        assert_eq!(fs::read_link(f.env.link()).unwrap(), copy);
        assert_eq!(fs::read(&copy).unwrap(), b"cli-v1");
        assert_eq!(fs::metadata(&copy).unwrap().permissions().mode() & 0o111, 0o111);
        assert!(profile::has_block(&read(&f.env.home.join(".profile"))));
        let bash = read(&f.env.home.join(".bash_profile"));
        assert!(bash.starts_with("export A=1\n") && profile::has_block(&bash));
        assert!(!f.env.home.join(".zprofile").exists());

        fs::remove_dir_all(f.t.0.join("app")).unwrap();
        assert_eq!(install_in(&f.env, &copy, false).unwrap().outcome, CliPathOutcome::Unchanged, "the copy survives the AppImage");
        assert!(f.env.link().exists());

        let app2 = f.t.0.join("app2");
        fs::create_dir_all(&app2).unwrap();
        fs::write(app2.join("tzip"), b"cli-v2-longer").unwrap();
        assert_eq!(install_in(&f.env, &app2.join("tzip"), false).unwrap().outcome, CliPathOutcome::Registered);
        assert_eq!(fs::read(&copy).unwrap(), b"cli-v2-longer");
    }

    #[test]
    fn profile_is_left_alone_when_the_folder_is_already_on_path() {
        let mut f = fixture("onpath", false, false);
        f.env.path_env = format!("/bin:{}", f.env.bin_dir().display());
        install_in(&f.env, &f.cli, false).unwrap();
        assert!(!f.env.home.join(".profile").exists());
        assert!(status_in(&f.env).0);
    }

    #[test]
    fn foreign_tzip_is_not_replaced_without_force() {
        let f = fixture("foreign", false, false);
        fs::create_dir_all(f.env.bin_dir()).unwrap();
        fs::write(f.env.link(), "#!/usr/bin/python3\n").unwrap();
        assert!(matches!(install_in(&f.env, &f.cli, false), Err(ShellError::Conflict(_))));
        assert_eq!(read(&f.env.link()), "#!/usr/bin/python3\n");
        assert_eq!(install_in(&f.env, &f.cli, true).unwrap().outcome, CliPathOutcome::Registered);
        assert_eq!(fs::read_link(f.env.link()).unwrap(), f.cli);

        let g = fixture("foreign-link", false, false);
        let other = g.t.0.join("other-tool");
        fs::write(&other, "x").unwrap();
        fs::create_dir_all(g.env.bin_dir()).unwrap();
        symlink(&other, g.env.link()).unwrap();
        assert!(matches!(install_in(&g.env, &g.cli, false), Err(ShellError::Conflict(_))));
        assert_eq!(fs::read_link(g.env.link()).unwrap(), other);
    }

    #[test]
    fn stale_links_are_repaired() {
        let f = fixture("stale", false, true);
        install_in(&f.env, &f.cli, false).unwrap();
        let moved = f.t.0.join("moved/Contents/MacOS");
        fs::create_dir_all(&moved).unwrap();
        fs::write(moved.join("tzip"), b"cli-v1").unwrap();
        fs::write(moved.join("tzip-desktop"), b"gui").unwrap();
        assert_eq!(install_in(&f.env, &moved.join("tzip"), false).unwrap().outcome, CliPathOutcome::Registered, "other TZip install");
        fs::remove_dir_all(&moved).unwrap();
        assert!(!status_in(&f.env).0, "a dangling link is not registered");
        assert_eq!(install_in(&f.env, &f.cli, false).unwrap().outcome, CliPathOutcome::Registered, "dangling link");
        assert_eq!(fs::read_link(f.env.link()).unwrap(), f.cli);
    }

    #[test]
    fn system_package_wins() {
        let f = fixture("system", false, false);
        fs::create_dir_all(f.env.system_cli.parent().unwrap()).unwrap();
        fs::write(&f.env.system_cli, "x").unwrap();
        assert_eq!(install_in(&f.env, &f.cli, false).unwrap().outcome, CliPathOutcome::SkippedSystemPackage);
        assert!(!f.env.link().exists() && !f.env.home.join(".profile").exists());
        assert!(status_in(&f.env).0);
    }

    #[test]
    fn uninstall_removes_only_what_we_created() {
        let f = fixture("uninstall", true, false);
        fs::write(f.env.home.join(".profile"), "export KEEP=1\n").unwrap();
        install_in(&f.env, &f.cli, false).unwrap();
        assert_eq!(uninstall_in(&f.env).unwrap().outcome, CliPathOutcome::Removed);
        assert!(fs::symlink_metadata(f.env.link()).is_err());
        assert!(!f.env.data_dir.join("tzip").exists());
        assert_eq!(read(&f.env.home.join(".profile")), "export KEEP=1\n");
        assert_eq!(uninstall_in(&f.env).unwrap().outcome, CliPathOutcome::Unchanged);

        let g = fixture("uninstall-foreign", false, false);
        fs::create_dir_all(g.env.bin_dir()).unwrap();
        fs::write(g.env.link(), "foreign").unwrap();
        assert_eq!(uninstall_in(&g.env).unwrap().outcome, CliPathOutcome::Unchanged);
        assert_eq!(read(&g.env.link()), "foreign");
    }

    #[test]
    fn cli_only_install_without_the_desktop_app_is_still_ours() {
        let f = fixture("cli-only", false, false);
        fs::remove_file(f.cli.parent().unwrap().join("tzip-desktop")).unwrap();
        install_in(&f.env, &f.cli, false).unwrap();
        let other = f.t.0.join("other-dir");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("tzip"), b"cli-v1").unwrap();
        assert_eq!(install_in(&f.env, &other.join("tzip"), false).unwrap().outcome, CliPathOutcome::Registered, "moved CLI-only install");
        assert_eq!(fs::read_link(f.env.link()).unwrap(), other.join("tzip"));
        assert_eq!(uninstall_in(&f.env).unwrap().outcome, CliPathOutcome::Removed);
        assert!(fs::symlink_metadata(f.env.link()).is_err());
        assert!(!record_path(&f.env).exists());
    }

    #[test]
    fn profile_file_created_by_us_is_deleted_on_uninstall() {
        let f = fixture("created", false, true);
        install_in(&f.env, &f.cli, false).unwrap();
        assert!(f.env.home.join(".zprofile").exists());
        uninstall_in(&f.env).unwrap();
        assert!(!f.env.home.join(".zprofile").exists());
    }
}
