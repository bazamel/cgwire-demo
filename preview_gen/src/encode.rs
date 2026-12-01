//! Frame sink: raw RGBA frames piped into an ffmpeg subprocess.

use std::io::Write;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};

pub struct Encoder {
    child: Child,
    stdin: Option<ChildStdin>,
}

/// Pick the best H.264 encoder this ffmpeg has, falling back to MPEG-4
/// part 2 so the tool still works on minimal ffmpeg builds.
pub fn detect_codec(ffmpeg: &str) -> Result<Vec<String>, String> {
    let out = Command::new(ffmpeg)
        .args(["-hide_banner", "-encoders"])
        .output()
        .map_err(|e| format!("could not run '{ffmpeg}': {e}. Install ffmpeg or pass --ffmpeg /path/to/ffmpeg"))?;
    let list = String::from_utf8_lossy(&out.stdout);
    let args: &[&str] = if list.contains("libx264") {
        &["-c:v", "libx264", "-preset", "veryfast", "-tune", "animation", "-pix_fmt", "yuv420p"]
    } else if list.contains("libopenh264") {
        &["-c:v", "libopenh264", "-b:v", "4M", "-pix_fmt", "yuv420p"]
    } else {
        &["-c:v", "mpeg4", "-q:v", "3", "-pix_fmt", "yuv420p"]
    };
    Ok(args.iter().map(|s| s.to_string()).collect())
}

impl Encoder {
    pub fn spawn(ffmpeg: &str, codec: &[String], crf: u32, out: &Path, w: u32, h: u32, fps: u32) -> Result<Self, String> {
        let mut cmd = Command::new(ffmpeg);
        cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba"])
            .args(["-s", &format!("{w}x{h}"), "-r", &fps.to_string(), "-i", "-", "-an"])
            .args(codec);
        if codec.iter().any(|c| c == "libx264") {
            cmd.args(["-crf", &crf.to_string()]);
        }
        cmd.args(["-movflags", "+faststart", "-threads", "2"])
            .arg(out)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit());
        let mut child = cmd.spawn().map_err(|e| format!("could not start ffmpeg: {e}"))?;
        let stdin = child.stdin.take();
        Ok(Encoder { child, stdin })
    }

    pub fn write(&mut self, rgba: &[u8]) -> Result<(), String> {
        match self.stdin.as_mut() {
            Some(s) => s.write_all(rgba).map_err(|e| format!("ffmpeg pipe closed: {e}")),
            None => Err("ffmpeg stdin unavailable".into()),
        }
    }

    pub fn finish(mut self) -> Result<(), String> {
        drop(self.stdin.take());
        let status = self.child.wait().map_err(|e| e.to_string())?;
        if status.success() { Ok(()) } else { Err(format!("ffmpeg exited with {status}")) }
    }
}
