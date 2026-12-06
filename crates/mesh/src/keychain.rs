//! Generic passwords in the macOS login Keychain, always through Apple's `/usr/bin/security`.
//!
//! An item trusts the program that made it; an app's own executables are signed anew by every
//! build and version, so an item one of them made would ask the person again after each update.
//! `/usr/bin/security` stays the same program: it makes and reads every item, so nothing
//! asks. The secret goes to it on stdin (`security -i`), never on a command line.
//!
//! Every call names the login Keychain of the account the process runs as, its home folder read
//! from the account database, never from `HOME`. An app started with another `HOME` (a test run, a
//! second installation) would otherwise send `security` to a folder with no Keychain, and macOS
//! would ask "Keychain Not Found" on every call.

use std::io::Write;
use std::process::{Command, Stdio};

const SECURITY: &str = "/usr/bin/security";
/// `security`'s exit status for "no such item".
const NOT_FOUND: i32 = 44;

/// `None` when there is no such item.
pub fn get(service: &str, account: &str) -> Result<Option<String>, String> {
    let output = Command::new(SECURITY).args(["find-generic-password", "-s", service, "-a", account, "-w"]).arg(login_keychain()?).stdin(Stdio::null()).output().map_err(|error| format!("cannot run {SECURITY}: {error}"))?;
    if output.status.success() {
        let text = String::from_utf8(output.stdout).map_err(|_| "the Keychain item is not text".to_owned())?;
        return Ok(Some(text.trim_end_matches('\n').to_owned()));
    }
    if output.status.code() == Some(NOT_FOUND) {
        return Ok(None);
    }
    Err(format!("Keychain: {}", String::from_utf8_lossy(&output.stderr).trim()))
}

/// Make the item, or replace its secret.
pub fn set(service: &str, account: &str, secret: &str) -> Result<(), String> {
    // One line of `security -i`, each value in quotes: no quote, backslash or control character
    // in them; the secret is plain ASCII, so `find-generic-password -w` gives it back as it is.
    let plain = |text: &str| !text.is_empty() && !text.chars().any(|c| c == '"' || c == '\\' || c.is_control());
    if !plain(service) || !plain(account) {
        return Err("the Keychain item's name has a quote, backslash or control character".to_owned());
    }
    if !plain(secret) || !secret.is_ascii() {
        return Err("only plain ASCII text without quotes or backslashes can be kept in the Keychain".to_owned());
    }
    let keychain = login_keychain()?;
    let mut child = Command::new(SECURITY).arg("-i").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|error| format!("cannot run {SECURITY}: {error}"))?;
    let line = format!("add-generic-password -U -s \"{service}\" -a \"{account}\" -w \"{secret}\" \"{keychain}\"\n");
    child.stdin.take().ok_or("no stdin")?.write_all(line.as_bytes()).map_err(|error| format!("Keychain: {error}"))?;
    let output = child.wait_with_output().map_err(|error| format!("Keychain: {error}"))?;
    let errors = String::from_utf8_lossy(&output.stderr);
    // `security -i` exits 0 even when a command fails; a failure is written to stderr.
    if !output.status.success() || !errors.trim().is_empty() {
        return Err(format!("Keychain: {}", errors.trim()));
    }
    Ok(())
}

/// Remove the item; no such item is not an error.
pub fn delete(service: &str, account: &str) -> Result<(), String> {
    let output = Command::new(SECURITY).args(["delete-generic-password", "-s", service, "-a", account]).arg(login_keychain()?).stdin(Stdio::null()).output().map_err(|error| format!("cannot run {SECURITY}: {error}"))?;
    if output.status.success() || output.status.code() == Some(NOT_FOUND) {
        return Ok(());
    }
    Err(format!("Keychain: {}", String::from_utf8_lossy(&output.stderr).trim()))
}

/// The login Keychain of the account this process runs as. Its home folder comes from the account
/// database (`getpwuid_r`), so a changed `HOME` cannot send `security` to a folder without one.
fn login_keychain() -> Result<String, String> {
    let mut buffer = vec![0 as libc::c_char; 16 * 1024];
    // SAFETY: `passwd` is plain C data; all zeroes is a valid empty value for `getpwuid_r` to fill.
    let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
    let mut found: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: every pointer is to a live local of the size passed; the strings `entry` points to
    // live in `buffer`, which outlives their only use below.
    let status = unsafe { libc::getpwuid_r(libc::getuid(), &mut entry, buffer.as_mut_ptr(), buffer.len(), &mut found) };
    if status != 0 || found.is_null() || entry.pw_dir.is_null() {
        return Err("this account has no home folder in the account database, so its login Keychain cannot be found".to_owned());
    }
    // SAFETY: `pw_dir` is non-null and NUL-terminated inside `buffer`.
    let home = unsafe { std::ffi::CStr::from_ptr(entry.pw_dir) }.to_string_lossy();
    let path = format!("{}/Library/Keychains/login.keychain-db", home.trim_end_matches('/'));
    // It goes into a quoted `security -i` line: a quote, backslash or control character would break it.
    if path.chars().any(|c| c == '"' || c == '\\' || c.is_control()) {
        return Err("the account's home folder name has a quote, backslash or control character, so its login Keychain cannot be named".to_owned());
    }
    Ok(path)
}
