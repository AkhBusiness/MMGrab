//! Everything that talks to yt-dlp.
use pmm_common::process::{Job, JobError};
use serde::Serialize;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};
use url::Url;

const HEIGHTS: [u32; 6] = [2160, 1440, 1080, 720, 480, 360];

/// What the page shows when something does not work.
#[derive(Debug, Serialize)]
pub struct Failure {
    pub error: String,
    pub cancelled: bool,
}

impl Failure {
    pub fn new(text: &str) -> Self {
        Self { error: text.into(), cancelled: false }
    }
}

impl From<JobError> for Failure {
    fn from(e: JobError) -> Self {
        match e {
            JobError::Busy => Self::new("Something is already running."),
            JobError::Cancelled => Self { error: "Cancelled".into(), cancelled: true },
            JobError::Start(_) => Self::new("The downloader could not start. Install MMGrab again."),
            JobError::Failed(stderr) => Self { error: friendly(&stderr), cancelled: false },
        }
    }
}

#[derive(Serialize)]
pub struct Video {
    url: String,
    title: String,
    author: String,
    duration: f64,
    thumbnail: String,
    heights: Vec<u32>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Progress {
    stage: &'static str,
    percent: Option<f64>,
    speed: f64,
    eta: f64,
}

pub struct YtDlp {
    tools: PathBuf,
    job: Job,
    /// The last video looked up: its link, and the file yt-dlp's answer is kept in.
    found: Mutex<Option<String>>,
    found_file: PathBuf,
}

impl YtDlp {
    pub fn new(tools: PathBuf) -> Self {
        let found_file = std::env::temp_dir().join(format!("mmgrab-{}.json", std::process::id()));
        Self { tools, job: Job::default(), found: Mutex::default(), found_file }
    }

    fn run(&self, args: &[String], on_line: impl FnMut(&str)) -> Result<(), JobError> {
        self.job.run(&self.tools.join("yt-dlp.exe"), args, on_line)
    }

    fn base_args(&self) -> Vec<String> {
        let deno = format!("deno:{}", self.tools.join("deno.exe").display());
        strings(&["--ignore-config", "--encoding", "utf-8", "--no-playlist", "--js-runtimes", &deno])
    }

    pub fn info(&self, link: &str) -> Result<Video, Failure> {
        let link = check_url(link)?;
        let mut args = self.base_args();
        args.extend(strings(&["--flat-playlist", "-J", "--", &link]));
        let mut json = String::new();
        self.run(&args, |line| json.push_str(line))?;
        let v: Value = serde_json::from_str(&json).map_err(|_| Failure::new("Could not read the video's details."))?;
        let video = read_video(&v, &link)?;
        // Keeping the answer means the download does not have to look the video up again.
        let kept = fs::write(&self.found_file, &json).is_ok();
        *self.found.lock().unwrap() = kept.then(|| video.url.clone());
        Ok(video)
    }

    pub fn download(
        &self,
        link: &str,
        mp3: bool,
        height: Option<u32>,
        folder: &Path,
        mut on_progress: impl FnMut(Progress),
    ) -> Result<PathBuf, Failure> {
        let link = check_url(link)?;
        let mut args = self.base_args();
        args.extend(strings(&[
            "--ffmpeg-location",
            &self.tools.to_string_lossy(),
            "--windows-filenames",
            "--newline",
            "--no-simulate",
            "--progress",
            "--progress-template",
            "download:PROG|%(info.vcodec)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s",
            "--print",
            "post_process:POST|",
            "--print",
            "after_move:FILE|%(filepath)s",
            "-P",
            &folder.to_string_lossy(),
        ]));
        if mp3 {
            args.extend(strings(&["-f", "ba/b", "-x", "--audio-format", "mp3", "--audio-quality", "0", "-o", "%(title).150B.%(ext)s"]));
        } else {
            let sort = match height {
                Some(h) if HEIGHTS.contains(&h) => format!("res:{h},vcodec:h264,acodec:aac"),
                _ => "res,vcodec:h264,acodec:aac".into(),
            };
            args.extend(strings(&["-f", "bv*+ba/b", "-S", &sort, "--merge-output-format", "mp4", "--remux-video", "mp4"]));
            args.extend(strings(&["-o", "%(title).150B [%(height)sp].%(ext)s"]));
        }

        let mut file = None;
        let mut on_line = |line: &str| {
            if let Some(path) = line.strip_prefix("FILE|") {
                file = Some(PathBuf::from(path));
            } else if let Some(p) = read_progress(line) {
                on_progress(p);
            }
        };
        let by_link = || [args.clone(), strings(&["--", &link])].concat();
        let known = self.found.lock().unwrap().as_deref() == Some(link.as_str());
        let result = if known {
            let saved = [args.clone(), strings(&["--load-info-json", &self.found_file.to_string_lossy()])].concat();
            match self.run(&saved, &mut on_line) {
                // The saved answer goes out of date after some hours, so look the video up again.
                Err(JobError::Failed(_)) => self.run(&by_link(), &mut on_line),
                other => other,
            }
        } else {
            self.run(&by_link(), &mut on_line)
        };
        result?;
        file.ok_or_else(|| Failure::new("The download finished but no file was saved."))
    }

    pub fn update(&self) -> Result<(), Failure> {
        Ok(self.run(&strings(&["--ignore-config", "-U"]), |_| {})?)
    }

    pub fn cancel(&self) {
        self.job.cancel();
    }

    pub fn close(&self) {
        self.cancel();
        let _ = fs::remove_file(&self.found_file);
    }
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn check_url(text: &str) -> Result<String, Failure> {
    let url = Url::parse(text.trim()).map_err(|_| Failure::new("That does not look like a link."))?;
    match url.scheme() {
        "http" | "https" => Ok(url.into()),
        _ => Err(Failure::new("Only http and https links work.")),
    }
}

fn read_video(v: &Value, link: &str) -> Result<Video, Failure> {
    if v["_type"] == "playlist" {
        return Err(Failure::new("This is a playlist or channel. Paste the link of a single video."));
    }
    if v["is_live"] == true {
        return Err(Failure::new("This is a live stream. Try again once it has ended."));
    }
    let text = |keys: &[&str]| keys.iter().find_map(|k| v[*k].as_str().filter(|s| !s.is_empty())).unwrap_or("").to_owned();
    let formats = v["formats"].as_array().map(Vec::as_slice).unwrap_or_default();
    let max = formats.iter().filter(|f| f["vcodec"] != "none").filter_map(|f| f["height"].as_u64()).max().unwrap_or(0);
    let page = text(&["webpage_url"]);
    let title = text(&["title"]);
    Ok(Video {
        url: if page.is_empty() { link.to_owned() } else { check_url(&page)? },
        title: if title.is_empty() { "Untitled".into() } else { title },
        author: text(&["uploader", "channel"]),
        duration: v["duration"].as_f64().unwrap_or(0.0),
        thumbnail: text(&["thumbnail"]),
        heights: HEIGHTS.into_iter().filter(|h| u64::from(*h) <= max).collect(),
    })
}

fn read_progress(line: &str) -> Option<Progress> {
    if line.starts_with("POST|") {
        return Some(Progress { stage: "finishing", percent: None, speed: 0.0, eta: 0.0 });
    }
    let parts: Vec<&str> = line.strip_prefix("PROG|")?.split('|').collect();
    let [vcodec, done, total, estimate, speed, eta] = parts[..] else { return None };
    // Unknown values arrive as "NA".
    let num = |s: &str| s.parse::<f64>().ok().filter(|n| n.is_finite()).unwrap_or(0.0);
    let size = if num(total) > 0.0 { num(total) } else { num(estimate) };
    Some(Progress {
        stage: if vcodec == "none" { "audio" } else { "video" },
        percent: (size > 0.0).then(|| (num(done) / size * 100.0).min(100.0)),
        speed: num(speed),
        eta: num(eta),
    })
}

fn friendly(stderr: &str) -> String {
    let line = stderr.lines().rev().find_map(|l| l.strip_prefix("ERROR:")).unwrap_or("").trim();
    // Drop the "[youtube]" style prefix.
    let raw = match line.strip_prefix('[').and_then(|l| l.split_once(']')) {
        Some((_, rest)) => rest.trim(),
        None => line,
    };
    let lower = raw.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    if has(&["unsupported url"]) {
        "No downloadable media was found at this link."
    } else if has(&["private video"]) {
        "This video is private."
    } else if has(&["not a bot"]) {
        "YouTube is asking for a sign-in to prove you are not a bot. Try again later."
    } else if has(&["getaddrinfo", "timed out", "unable to connect"]) {
        "Could not connect. Check your internet connection."
    } else if has(&["http error 403", "signature", "nsig"]) {
        "The site refused the download. Try \"Update downloader\", then try again."
    } else if raw.is_empty() {
        "Something went wrong."
    } else {
        raw
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn links() {
        assert_eq!(check_url("hello").unwrap_err().error, "That does not look like a link.");
        assert_eq!(check_url("file:///c:/x").unwrap_err().error, "Only http and https links work.");
        assert_eq!(check_url(" https://youtu.be/a ").unwrap(), "https://youtu.be/a");
    }

    #[test]
    fn progress_lines() {
        let p = read_progress("PROG|none|50|NA|200|10.5|NA").unwrap();
        assert_eq!(p, Progress { stage: "audio", percent: Some(25.0), speed: 10.5, eta: 0.0 });
        assert_eq!(read_progress("PROG|avc1|50|NA|NA|NA|NA").unwrap().percent, None);
        assert_eq!(read_progress("POST|").unwrap().stage, "finishing");
        assert_eq!(read_progress("anything else"), None);
    }

    #[test]
    fn videos_and_playlists() {
        let v = json!({ "title": "T", "channel": "C", "webpage_url": "https://x.test/1", "duration": 5,
            "formats": [{ "vcodec": "none", "height": 9999 }, { "vcodec": "avc1", "height": 720 }] });
        let video = read_video(&v, "https://x.test/").unwrap();
        assert_eq!((video.heights, video.author.as_str()), (vec![720, 480, 360], "C"));
        assert!(read_video(&json!({ "_type": "playlist" }), "https://x.test/").is_err());
    }

    #[test]
    fn messages() {
        assert_eq!(friendly("WARNING: x\nERROR: [youtube] abc: Private video. Sign in"), "This video is private.");
        assert_eq!(friendly("ERROR: [x] odd problem"), "odd problem");
        assert_eq!(friendly(""), "Something went wrong.");
    }
}
