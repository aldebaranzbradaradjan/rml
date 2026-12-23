//! A virtual X screen (Xvfb) and the tools acting on it: xdotool for the mouse and the
//! keyboard, xwd for the captures.

use std::io::{BufRead, BufReader, Write as _};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// How long Xvfb may take to start.
const START_TIMEOUT: Duration = Duration::from_secs(20);

/// A virtual X screen, stopped when dropped.
pub struct Display {
    xvfb: Child,
    /// `:<n>`.
    pub name: String,
}

impl Display {
    /// Start a screen of `width` × `height` pixels, Xvfb writing its messages in `log`.
    /// Xvfb chooses a free display number and writes it when it accepts connections
    /// (`-displayfd`): screens started at the same time don't race for a number, as with
    /// `xvfb-run -a`.
    pub fn start(width: u32, height: u32, log: &Path) -> Result<Display, String> {
        let log_file = std::fs::File::create(log).map_err(|e| format!("{}: {e}", log.display()))?;
        let mut xvfb = Command::new("Xvfb")
            // `-noreset`: without it, the server resets when its last client leaves (each
            // xdotool waiting for the window is one), and an app connecting then fails.
            .args(["-displayfd", "1", "-screen", "0", &format!("{width}x{height}x24"), "-nolisten", "tcp", "-noreset"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(log_file)
            .spawn()
            .map_err(|e| format!("Xvfb: {e} (is it installed? the package is xorg-server-xvfb or xvfb)"))?;
        let stdout = xvfb.stdout.take().expect("piped");
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let read = BufReader::new(stdout).read_line(&mut line);
            let _ = send.send(read.map(|_| line));
        });
        let number = match receive.recv_timeout(START_TIMEOUT) {
            Ok(Ok(line)) => line.trim().parse::<u32>().ok(),
            _ => None,
        };
        let Some(number) = number else {
            let _ = xvfb.kill();
            let _ = xvfb.wait();
            return Err("Xvfb didn't start".into());
        };
        Ok(Display { xvfb, name: format!(":{number}") })
    }

    /// A command run on this screen. An app trying Wayland first finds none: without
    /// `WAYLAND_DISPLAY`, libwayland would try `wayland-0`, which may be the desktop.
    pub fn command(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut command = Command::new(program);
        command.env("DISPLAY", &self.name).env("WAYLAND_DISPLAY", "rml-drive-no-wayland").env_remove("WAYLAND_SOCKET");
        // The look of the machine's desktop isn't read: the captures are the same everywhere.
        command.env("SYSTEM_LOOK", "off");
        command
    }

    /// Run a tool on this screen; its output.
    pub fn run(&self, program: &str, args: &[&str], input: Option<&str>) -> Result<Vec<u8>, String> {
        let mut command = self.command(program);
        command.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
        command.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
        let mut child = command.spawn().map_err(|e| format!("{program}: {e} (is it installed?)"))?;
        if let Some(input) = input {
            let mut stdin = child.stdin.take().expect("piped");
            stdin.write_all(input.as_bytes()).map_err(|e| format!("{program}: {e}"))?;
        }
        let output = child.wait_with_output().map_err(|e| format!("{program}: {e}"))?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(format!("{program} {}: {}", args.join(" "), err.trim()));
        }
        Ok(output.stdout)
    }

    /// Run xdotool.
    pub fn xdotool(&self, args: &[&str]) -> Result<String, String> {
        self.run("xdotool", args, None).map(|out| String::from_utf8_lossy(&out).into_owned())
    }

    /// The visible top-level windows of a miniquad app (there is no window manager: they
    /// are children of the root).
    pub fn app_windows(&self) -> Result<Vec<String>, String> {
        let args = ["search", "--onlyvisible", "--maxdepth", "1", "--class", "miniquad-application"];
        let output = self.command("xdotool").args(args).stdin(Stdio::null()).output();
        let output = output.map_err(|e| format!("xdotool: {e} (is it installed?)"))?;
        // xdotool exits with 1, saying nothing, when it finds no window.
        if !output.status.success() && !output.stderr.is_empty() {
            return Err(format!("xdotool search: {}", String::from_utf8_lossy(&output.stderr).trim()));
        }
        Ok(String::from_utf8_lossy(&output.stdout).split_whitespace().map(str::to_string).collect())
    }

    /// The content of a window, from xwd.
    pub fn capture(&self, window: &str) -> Result<crate::image::Image, String> {
        let xwd = self.run("xwd", &["-silent", "-id", window], None)?;
        crate::image::Image::from_xwd(&xwd)
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        let _ = self.xvfb.kill();
        let _ = self.xvfb.wait();
    }
}

/// An app running on a screen, stopped when dropped.
pub struct App {
    pub child: Child,
}

impl App {
    /// Whether it exited, and how.
    pub fn exited(&mut self) -> Option<std::process::ExitStatus> {
        self.child.try_wait().ok().flatten()
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The last lines of a log, to show why an app stopped.
pub fn tail(path: &Path, lines: usize) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}
