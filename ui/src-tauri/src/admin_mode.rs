//! Optional "run as administrator" for the Windows login task.
//!
//! Windows (UIPI) drops mouse and keyboard input injected by a normal-privilege
//! process into elevated windows such as Task Manager. Running MineShare itself
//! elevated is the only unsigned-build way around that, so it is an explicit,
//! user-chosen switch that rewrites only the run level of the `MineShareLaunch`
//! task (one UAC prompt) and restarts the app through it.
use anyhow::Result;
use serde::Serialize;

#[derive(Serialize)]
pub struct Status {
    /// Only Windows has this problem.
    supported: bool,
    /// The login task exists, which the switch needs.
    available: bool,
    /// The task is set to run with the highest privileges.
    enabled: bool,
    /// This running process is elevated right now.
    elevated: bool,
}

pub fn status() -> Result<Status> {
    platform::status()
}

pub fn set(enabled: bool) -> Result<Status> {
    platform::set(enabled)
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use anyhow::{Context, ensure};
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const READ: &str = r#"
$t=Get-ScheduledTask -TaskName MineShareLaunch -ErrorAction SilentlyContinue
$admin=([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if(-not $t){'missing|'+$admin}elseif($t.Principal.RunLevel -eq 'Highest'){'admin|'+$admin}else{'user|'+$admin}
"#;

    // Run elevated. Only the run level changes; the task's triggers and action stay.
    // The app is then restarted through the task so it picks up the new level.
    fn script(level: &str) -> String {
        format!(
            r#"
$ErrorActionPreference='Stop'
$t=Get-ScheduledTask -TaskName MineShareLaunch
$p=New-ScheduledTaskPrincipal -UserId $t.Principal.UserId -LogonType Interactive -RunLevel {level}
Set-ScheduledTask -TaskName MineShareLaunch -Principal $p | Out-Null
Start-Sleep -Seconds 1
Get-Process mineshare-app -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Seconds 2
Start-ScheduledTask -TaskName MineShareLaunch
"#
        )
    }

    fn base64_utf16(text: &str) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk
                .iter()
                .enumerate()
                .fold(0u32, |acc, (i, b)| acc | (u32::from(*b) << (16 - 8 * i)));
            for i in 0..4 {
                if i <= chunk.len() {
                    out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    fn powershell(command: &str) -> Result<String> {
        let output = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", command])
            .creation_flags(0x0800_0000)
            .output()
            .context("run PowerShell")?;
        ensure!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    pub fn status() -> Result<Status> {
        let out = powershell(READ)?;
        let (state, elevated) = out.split_once('|').unwrap_or(("missing", "False"));
        Ok(Status {
            supported: true,
            available: state != "missing",
            enabled: state == "admin",
            elevated: elevated.eq_ignore_ascii_case("true"),
        })
    }

    pub fn set(enabled: bool) -> Result<Status> {
        ensure!(
            status()?.available,
            "Turn on \"start at sign-in\" first, then try again."
        );
        let encoded = base64_utf16(&script(if enabled { "Highest" } else { "Limited" }));
        // One UAC prompt. Declining it makes Start-Process fail and nothing changes.
        powershell(&format!(
            "Start-Process powershell.exe -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList '-NoProfile','-NonInteractive','-EncodedCommand','{encoded}'"
        ))
        .context("administrator approval was not given")?;
        // On success the elevated script restarts the app, so this is rarely reached.
        status()
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn base64_matches_known_vectors() {
            // "Hi" as UTF-16LE is 48 00 69 00.
            assert_eq!(super::base64_utf16("Hi"), "SABpAA==");
            assert_eq!(super::base64_utf16("a"), "YQA=");
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use super::*;
    pub fn status() -> Result<Status> {
        Ok(Status {
            supported: false,
            available: false,
            enabled: false,
            elevated: false,
        })
    }
    pub fn set(_: bool) -> Result<Status> {
        anyhow::bail!("Administrator mode is only needed on Windows")
    }
}
