//! ffmpeg integration.
//!
//! Frames are rendered as RGBA and streamed to ffmpeg over stdin as raw video,
//! which avoids temporary frame files and keeps the pipeline simple. ffmpeg
//! performs the actual encoding.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use anyhow::{bail, Context, Result};
use image::RgbaImage;

use animation_builder_core::app_config::FfmpegConfig;
use animation_builder_core::config::ResolvedOutput;

/// Check that the configured ffmpeg binary can be executed and return its
/// version line.
pub fn verify(ffmpeg: &FfmpegConfig) -> Result<String> {
    let output = Command::new(&ffmpeg.binary)
        .arg("-version")
        .output()
        .with_context(|| {
            format!(
                "failed to execute ffmpeg binary {:?}; install ffmpeg or set [ffmpeg].binary \
                 in the application config",
                ffmpeg.binary
            )
        })?;

    if !output.status.success() {
        bail!(
            "ffmpeg binary {:?} exited with {}: {}",
            ffmpeg.binary,
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(stdout.lines().next().unwrap_or("ffmpeg").to_string())
}

/// A running ffmpeg process fed with raw RGBA frames.
pub struct VideoEncoder {
    child: Option<Child>,
    stdin: Option<BufWriter<ChildStdin>>,
    stderr_thread: Option<JoinHandle<()>>,
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
    output_path: PathBuf,
    frames_written: u64,
    finished: bool,
}

impl VideoEncoder {
    /// Start ffmpeg for `output`.
    pub fn start(output: &ResolvedOutput, ffmpeg: &FfmpegConfig) -> Result<Self> {
        if let Some(parent) = output
            .path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent).with_context(|| {
                format!("failed to create output directory {}", parent.display())
            })?;
        }

        let args = build_args(output, ffmpeg)?;
        tracing::info!(
            command = %display_command(&ffmpeg.binary, &args),
            "starting ffmpeg"
        );

        let mut child = Command::new(&ffmpeg.binary)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("failed to start ffmpeg binary {:?}", ffmpeg.binary))?;

        let stdin = child
            .stdin
            .take()
            .context("ffmpeg did not provide a stdin pipe")?;
        let stderr = child
            .stderr
            .take()
            .context("ffmpeg did not provide a stderr pipe")?;

        let stderr_tail = Arc::new(Mutex::new(VecDeque::with_capacity(64)));
        let tail = Arc::clone(&stderr_tail);
        let stderr_thread = std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                tracing::warn!(target: "ffmpeg", "{line}");
                if let Ok(mut tail) = tail.lock() {
                    if tail.len() >= 64 {
                        tail.pop_front();
                    }
                    tail.push_back(line);
                }
            }
        });

        Ok(Self {
            child: Some(child),
            stdin: Some(BufWriter::with_capacity(1 << 20, stdin)),
            stderr_thread: Some(stderr_thread),
            stderr_tail,
            output_path: output.path.clone(),
            frames_written: 0,
            finished: false,
        })
    }

    /// Write one RGBA frame. The canvas must have exactly the output
    /// dimensions; ffmpeg converts it to the target pixel format.
    pub fn write_frame(&mut self, frame: &RgbaImage) -> Result<()> {
        let write_result = {
            let stdin = self
                .stdin
                .as_mut()
                .context("cannot write frame: ffmpeg stdin is closed")?;
            stdin.write_all(frame.as_raw())
        };

        if let Err(error) = write_result {
            let detail = self.collect_failure("failed to write frame to ffmpeg");
            bail!("{detail}: {error}");
        }
        self.frames_written += 1;
        Ok(())
    }

    /// Describe the process status and the last stderr lines after a failure,
    /// then shut the encoder down.
    fn collect_failure(&mut self, context: &str) -> String {
        self.stdin.take();
        let status = self.child.as_mut().and_then(|child| child.wait().ok());
        self.child = None;
        self.finished = true;
        if let Some(thread) = self.stderr_thread.take() {
            let _ = thread.join();
        }

        let tail = self.stderr_snapshot();
        let mut message = context.to_string();
        if let Some(status) = status {
            message.push_str(&format!(" (ffmpeg exited with {status})"));
        }
        if !tail.trim().is_empty() {
            message.push_str(":\n");
            message.push_str(&tail);
        }
        message
    }

    fn stderr_snapshot(&self) -> String {
        self.stderr_tail
            .lock()
            .map(|lines| lines.iter().cloned().collect::<Vec<_>>().join("\n"))
            .unwrap_or_default()
    }

    /// Flush the remaining frames, wait for ffmpeg and verify that it succeeded.
    pub fn finish(mut self) -> Result<()> {
        if let Some(mut stdin) = self.stdin.take() {
            let flush_result = stdin.flush();
            drop(stdin);
            if let Err(error) = flush_result {
                let detail = self.collect_failure("failed to flush frames to ffmpeg");
                bail!("{detail}: {error}");
            }
        }

        let status = self
            .child
            .as_mut()
            .context("ffmpeg process is missing")?
            .wait()
            .context("failed to wait for ffmpeg")?;
        self.finished = true;
        self.child = None;

        if let Some(thread) = self.stderr_thread.take() {
            let _ = thread.join();
        }

        if !status.success() {
            let tail = self.stderr_snapshot();
            if tail.trim().is_empty() {
                bail!("ffmpeg exited with {status}");
            }
            bail!("ffmpeg exited with {status}:\n{tail}");
        }

        let size = std::fs::metadata(&self.output_path)
            .map(|metadata| metadata.len())
            .unwrap_or(0);
        tracing::info!(
            output = %self.output_path.display(),
            frames = self.frames_written,
            bytes = size,
            "ffmpeg finished"
        );
        Ok(())
    }
}

impl Drop for VideoEncoder {
    fn drop(&mut self) {
        if !self.finished {
            // Closing stdin first lets ffmpeg finish cleanly when possible;
            // killing is a fallback for partial/failed renders.
            self.stdin.take();
            if let Some(mut child) = self.child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        if let Some(thread) = self.stderr_thread.take() {
            let _ = thread.join();
        }
    }
}

fn build_args(output: &ResolvedOutput, ffmpeg: &FfmpegConfig) -> Result<Vec<String>> {
    let extension = output
        .path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    let mut args = vec![
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "warning".to_string(),
        "-y".to_string(),
        "-f".to_string(),
        "rawvideo".to_string(),
        "-pixel_format".to_string(),
        "rgba".to_string(),
        "-video_size".to_string(),
        format!("{}x{}", output.width, output.height),
        "-framerate".to_string(),
        output.fps.to_string(),
        "-i".to_string(),
        "pipe:0".to_string(),
    ];

    let odd_dimensions = output.width % 2 != 0 || output.height % 2 != 0;
    let even_filter = "scale=trunc(iw/2)*2:trunc(ih/2)*2";

    match extension.as_str() {
        "mp4" | "mov" | "mkv" => {
            if odd_dimensions {
                args.push("-vf".to_string());
                args.push(even_filter.to_string());
            }
            args.extend([
                "-c:v".to_string(),
                "libx264".to_string(),
                "-preset".to_string(),
                ffmpeg.preset.clone(),
                "-crf".to_string(),
                ffmpeg.crf.to_string(),
                "-pix_fmt".to_string(),
                "yuv420p".to_string(),
            ]);
            if extension != "mkv" {
                args.extend(["-movflags".to_string(), "+faststart".to_string()]);
            }
        }
        "webm" => {
            if odd_dimensions {
                args.push("-vf".to_string());
                args.push(even_filter.to_string());
            }
            args.extend([
                "-c:v".to_string(),
                "libvpx-vp9".to_string(),
                "-crf".to_string(),
                ffmpeg.webm_crf.to_string(),
                "-b:v".to_string(),
                "0".to_string(),
                "-pix_fmt".to_string(),
                "yuv420p".to_string(),
            ]);
        }
        "gif" => {
            args.extend([
                "-vf".to_string(),
                "split[s0][s1];[s0]palettegen=stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=5"
                    .to_string(),
                "-loop".to_string(),
                "0".to_string(),
            ]);
        }
        other => {
            bail!("unsupported output extension {other:?}; supported: mp4, mov, mkv, webm, gif")
        }
    }

    args.push("-an".to_string());

    if let Some(threads) = ffmpeg.threads {
        args.push("-threads".to_string());
        args.push(threads.to_string());
    }

    args.extend(ffmpeg.extra_args.iter().cloned());
    args.push(output.path.display().to_string());
    Ok(args)
}

fn display_command(binary: &str, args: &[String]) -> String {
    let mut command = quote(binary);
    for arg in args {
        command.push(' ');
        command.push_str(&quote(arg));
    }
    command
}

fn quote(value: &str) -> String {
    if value.is_empty()
        || value
            .chars()
            .any(|character| character.is_whitespace() || matches!(character, '\'' | '"'))
    {
        format!("{value:?}")
    } else {
        value.to_string()
    }
}

/// Return true when the file extension is a video container we can write.
pub fn is_supported_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "mp4" | "mov" | "mkv" | "webm" | "gif"
            )
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn output(path: &str) -> ResolvedOutput {
        ResolvedOutput {
            path: PathBuf::from(path),
            width: 1920,
            height: 1080,
            fps: 30,
            background: Rgba([0, 0, 0, 255]),
        }
    }

    #[test]
    fn mp4_args_include_x264_and_faststart() {
        let args = build_args(&output("out.mp4"), &FfmpegConfig::default()).unwrap();
        let joined = args.join(" ");
        assert!(joined.contains("libx264"));
        assert!(joined.contains("+faststart"));
        assert!(joined.contains("rawvideo"));
        assert!(joined.ends_with("out.mp4"));
    }

    #[test]
    fn webm_args_use_vp9() {
        let args = build_args(&output("out.webm"), &FfmpegConfig::default()).unwrap();
        assert!(args.join(" ").contains("libvpx-vp9"));
    }

    #[test]
    fn gif_args_use_palette() {
        let args = build_args(&output("out.gif"), &FfmpegConfig::default()).unwrap();
        assert!(args.join(" ").contains("palettegen"));
    }

    #[test]
    fn odd_dimensions_add_an_even_scale_filter() {
        let mut output = output("out.mp4");
        output.width = 641;
        output.height = 481;
        let args = build_args(&output, &FfmpegConfig::default()).unwrap();
        assert!(args.join(" ").contains("trunc(iw/2)*2"));
    }

    #[test]
    fn unsupported_extension_is_rejected() {
        let error = build_args(&output("out.avi"), &FfmpegConfig::default()).unwrap_err();
        assert!(error.to_string().contains("unsupported"));
    }
}
