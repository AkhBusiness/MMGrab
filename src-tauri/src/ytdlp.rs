//! Everything that talks to yt-dlp.
use pmm_common::process::{Job, JobError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU32, Ordering},
        Mutex,
    },
};
use url::Url;

/// More than this from one playlist would be too much for the list on the page.
const MAX_PLAYLIST: usize = 1000;

/// Unfinished files stay in here, inside the save folder, until the download is complete.
const UNFINISHED: &str = "MMGrab unfinished";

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
#[serde(rename_all = "camelCase")]
pub struct Video {
    url: String,
    title: String,
    author: String,
    duration: f64,
    thumbnail: String,
    /// How many videos the post holds.
    count: usize,
    has_video: bool,
    has_audio: bool,
    /// The qualities on offer, best first. For tall videos this is the width, as in "1080p".
    heights: Vec<u64>,
    subtitles: Vec<Subtitle>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Subtitle {
    code: String,
    name: String,
    /// Made by YouTube's speech recognition, not by a person.
    auto: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Mp4,
    Mp3,
}

#[derive(Deserialize)]
pub struct WantedSubtitle {
    code: String,
    auto: bool,
}

#[derive(Deserialize)]
pub struct Wanted {
    /// Which item of the queue this is.
    id: String,
    url: String,
    kind: Kind,
    height: Option<u64>,
    /// The name of the playlist the video came from, if any.
    subfolder: Option<String>,
    /// The file name the user chose. None keeps the video's own name.
    name: Option<String>,
    subtitle: Option<WantedSubtitle>,
}

pub struct Downloaded {
    pub files: Vec<PathBuf>,
    /// None when no subtitles were asked for.
    pub subtitles: Option<bool>,
}

#[derive(Serialize)]
pub struct Playlist {
    title: String,
    author: String,
    videos: Vec<PlaylistVideo>,
    /// Private or deleted videos, which cannot be downloaded.
    skipped: usize,
    /// How many videos YouTube says there are.
    total: u64,
}

#[derive(Serialize)]
pub struct PlaylistVideo {
    url: String,
    title: String,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Found {
    Video(Video),
    Playlist(Playlist),
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Progress {
    stage: &'static str,
    /// Which video of the post this is, and out of how many. 0 when there is only one.
    item: u32,
    count: u32,
    percent: Option<f64>,
    speed: f64,
    eta: f64,
}

pub struct YtDlp {
    tools: PathBuf,
    /// The queue: one download at a time.
    job: Job,
    /// Looking up a video for the page, which also works while something downloads.
    find: Job,
    /// Videos already looked up: the link, and the file yt-dlp's answer is kept in.
    found: Mutex<HashMap<String, PathBuf>>,
    found_dir: PathBuf,
    found_count: AtomicU32,
    /// Chosen file names in use since the app opened, and which download each belongs to.
    names: Mutex<HashMap<PathBuf, String>>,
    /// Where the unfinished files of each queue item are.
    parts: Mutex<HashMap<String, PathBuf>>,
}

impl YtDlp {
    pub fn new(tools: PathBuf) -> Self {
        let found_dir = std::env::temp_dir().join(format!("mmgrab-{}", std::process::id()));
        Self {
            tools,
            job: Job::default(),
            find: Job::default(),
            found: Mutex::default(),
            found_dir,
            found_count: AtomicU32::new(0),
            names: Mutex::default(),
            parts: Mutex::default(),
        }
    }

    fn run_as(&self, job: &Job, args: &[String], on_line: impl FnMut(&str)) -> Result<(), JobError> {
        job.run(&self.tools.join("yt-dlp.exe"), args, on_line)
    }

    fn run(&self, args: &[String], on_line: impl FnMut(&str)) -> Result<(), JobError> {
        self.run_as(&self.job, args, on_line)
    }

    fn base_args(&self) -> Vec<String> {
        let deno = format!("deno:{}", self.tools.join("deno.exe").display());
        strings(&["--ignore-config", "--encoding", "utf-8", "--no-playlist", "--js-runtimes", &deno])
    }

    /// `queued` is for a link the queue has reached, so that cancelling the queue's work stops it too.
    pub fn info(&self, link: &str, queued: bool) -> Result<Found, Failure> {
        let link = check_url(link)?;
        let mut args = self.base_args();
        args.extend(strings(&["--flat-playlist", "--playlist-end", &MAX_PLAYLIST.to_string(), "-J", "--", &link]));
        let mut json = String::new();
        self.run_as(if queued { &self.job } else { &self.find }, &args, |line| json.push_str(line))?;
        let v: Value = serde_json::from_str(&json).map_err(|_| Failure::new("Could not read the video's details."))?;
        if let Some(playlist) = read_playlist(&v) {
            // Playlists are added to the queue as separate videos, so the queue itself never meets one.
            return if queued { Err(Failure::new(PLAYLIST_ALONE)) } else { playlist.map(Found::Playlist) };
        }
        let video = read_video(&v, &link)?;
        // Keeping the answer means the download does not have to look the video up again.
        let file = self.found_dir.join(format!("{}.json", self.found_count.fetch_add(1, Ordering::Relaxed)));
        if fs::create_dir_all(&self.found_dir).and_then(|()| fs::write(&file, &json)).is_ok() {
            if let Some(old) = self.found.lock().unwrap().insert(video.url.clone(), file) {
                let _ = fs::remove_file(old);
            }
        }
        Ok(Found::Video(video))
    }

    pub fn download(&self, wanted: &Wanted, folder: &Path, mut on_progress: impl FnMut(Progress)) -> Result<Downloaded, Failure> {
        let link = check_url(&wanted.url)?;
        if !is_id(&wanted.id) {
            return Err(Failure::new("Something went wrong."));
        }
        // After a pause this is the same place as before, even if the save folder was changed.
        let unfinished = self.parts.lock().unwrap().entry(wanted.id.clone()).or_insert_with(|| folder.join(UNFINISHED).join(&wanted.id)).clone();
        let folder = match &wanted.subfolder {
            Some(name) => folder.join(folder_name(name)),
            None => folder.to_owned(),
        };
        let room = name_room(&[&folder, &unfinished]).ok_or_else(|| Failure::new(LONG_FOLDER))?;
        let known = self.found.lock().unwrap().remove(&link);
        let result = self.fetch(wanted, &link, &folder, &unfinished, room, known.as_deref(), &mut on_progress);
        if let Some(file) = known {
            let _ = fs::remove_file(file);
        }
        let done = result?;
        self.discard(&wanted.id);
        Ok(done)
    }

    #[allow(clippy::too_many_arguments)]
    fn fetch(&self, wanted: &Wanted, link: &str, folder: &Path, unfinished: &Path, room: usize, known: Option<&Path>, on_progress: &mut impl FnMut(Progress)) -> Result<Downloaded, Failure> {
        let ext = if let Kind::Mp3 = wanted.kind { "mp3" } else { "mp4" };
        let owner = format!("{link} {ext} {:?}", wanted.height);
        let mut chosen = wanted.name.clone();
        let (files, common) = loop {
            let name = if let Some(chosen) = &chosen {
                // The videos of one post get a number each.
                let short: String = chosen.chars().take(room).collect();
                self.free_name(folder, &clean_name(&short), ext, &owner) + "%(playlist_index& {}|)s"
            } else if let (Kind::Mp4, Some(h)) = (&wanted.kind, wanted.height) {
                format!("{} [{h}p]", file_name(link, room))
            } else {
                file_name(link, room)
            };
            let common = self.common_args(folder, &name);
            let (files, fetched, seconds) = self.fetch_as(wanted, link, unfinished, &common, known, on_progress)?;
            // Two videos can have the same title. yt-dlp then takes the other one's file for this
            // download, so ask for a name of its own.
            if let (None, false, [file]) = (&chosen, fetched, &files[..]) {
                if self.is_other(file, link, seconds) {
                    chosen = Some(file.file_stem().unwrap_or_default().to_string_lossy().into_owned());
                    continue;
                }
            }
            break (files, common);
        };
        if files.is_empty() {
            return Err(Failure::new("The download finished but no file was saved."));
        }
        let mut names = self.names.lock().unwrap();
        for file in &files {
            names.insert(name_key(file), owner.clone());
        }
        drop(names);
        let subtitles = wanted.subtitle.as_ref().map(|subtitle| {
            on_progress(Progress::stage("subtitles"));
            // The video is safe by now, so a problem here must not count as a failed download.
            self.subtitles(subtitle, common, link, known, &files)
        });
        Ok(Downloaded { files, subtitles })
    }

    /// Whether a file that was already there belongs to another video.
    fn is_other(&self, file: &Path, link: &str, seconds: Option<f64>) -> bool {
        if let Some(owner) = self.names.lock().unwrap().get(&name_key(file)) {
            return !owner.starts_with(&format!("{link} "));
        }
        // Saved some other time, so all there is to go by is how long it is.
        let mut length = None;
        let args = strings(&["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", &file.to_string_lossy()]);
        let _ = self.job.run(&self.tools.join("ffprobe.exe"), &args, |line| length = length.or(line.trim().parse::<f64>().ok()));
        matches!((length, seconds), (Some(a), Some(b)) if (a - b).abs() > 2.0)
    }

    fn common_args(&self, folder: &Path, name: &str) -> Vec<String> {
        // Shared by the video and its subtitles, so that they get the same name.
        let mut common = self.base_args();
        common.extend(strings(&[
            "--ffmpeg-location",
            &self.tools.to_string_lossy(),
            "--windows-filenames",
            "-P",
            &folder.to_string_lossy(),
            "-o",
            &format!("{name}.%(ext)s"),
        ]));
        common
    }

    /// Downloads once. Returns the files, whether anything was downloaded for them, and the length of the video.
    fn fetch_as(&self, wanted: &Wanted, link: &str, unfinished: &Path, common: &[String], known: Option<&Path>, on_progress: &mut impl FnMut(Progress)) -> Result<(Vec<PathBuf>, bool, Option<f64>), JobError> {
        let mut args = common.to_vec();
        args.extend(strings(&[
            "-P",
            &format!("temp:{}", unfinished.display()),
            "--newline",
            "--no-simulate",
            "--progress",
            "--progress-template",
            "download:PROG|%(info.playlist_index)s|%(info.playlist_count)s|%(info.vcodec)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s",
            "--print",
            "post_process:POST|",
            "--print",
            "after_move:FILE|%(duration)s|%(filepath)s",
        ]));
        if let Kind::Mp3 = wanted.kind {
            args.extend(strings(&["-f", sound_format(link), "-x", "--audio-format", "mp3", "--audio-quality", "0"]));
        } else {
            let res = wanted.height.map_or("res".into(), |h| format!("res:{h}"));
            let sort = format!("{res},vcodec:h264,acodec:aac");
            args.extend(strings(&["-f", "bv*+ba/b", "-S", &sort, "--merge-output-format", "mp4", "--remux-video", "mp4"]));
        }

        let (mut files, mut fetched, mut seconds) = (Vec::new(), false, None);
        self.run_known(&args, link, known, |line| {
            if let Some((length, path)) = line.strip_prefix("FILE|").and_then(|l| l.split_once('|')) {
                seconds = length.parse().ok();
                let path = PathBuf::from(path);
                if !files.contains(&path) {
                    files.push(path);
                }
            } else if let Some(p) = read_progress(line) {
                fetched |= p.stage != "finishing";
                on_progress(p);
            }
        })?;
        Ok((files, fetched, seconds))
    }

    /// Deletes what an item left unfinished.
    pub fn discard(&self, id: &str) {
        let Some(dir) = self.parts.lock().unwrap().remove(id) else { return };
        // The path may come from the saved queue, so make sure it is one of ours before deleting.
        let Some(parent) = dir.parent().filter(|p| is_id(id) && p.ends_with(UNFINISHED) && dir.ends_with(id)) else { return };
        // Windows can hold on to the files for a moment after the downloader was stopped.
        for _ in 0..10 {
            if !dir.exists() || fs::remove_dir_all(&dir).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        // Only works once it is empty.
        let _ = fs::remove_dir(parent);
    }

    /// What has to be remembered with the queue for paused downloads to go on later.
    pub fn remember(&self) -> Value {
        serde_json::json!({ "names": *self.names.lock().unwrap(), "parts": *self.parts.lock().unwrap() })
    }

    pub fn restore(&self, all: &Value) {
        *self.names.lock().unwrap() = serde_json::from_value(all["names"].clone()).unwrap_or_default();
        *self.parts.lock().unwrap() = serde_json::from_value(all["parts"].clone()).unwrap_or_default();
    }

    /// Adds "(2)" and so on when the name belongs to another video. Without this yt-dlp would take
    /// the other video's file for a finished download. The same download keeps its name, so that it
    /// can go on after a pause.
    fn free_name(&self, folder: &Path, name: &str, ext: &str, owner: &str) -> String {
        let mut names = self.names.lock().unwrap();
        let mut n = 1;
        loop {
            let candidate = if n == 1 { name.to_owned() } else { format!("{name} ({n})") };
            let key = name_key(&folder.join(format!("{candidate}.{ext}")));
            match names.get(&key) {
                Some(o) if o == owner => return candidate,
                None if !["", " 1", " 01"].iter().any(|i| folder.join(format!("{candidate}{i}.{ext}")).exists()) => {
                    names.insert(key, owner.to_owned());
                    return candidate;
                }
                _ => n += 1,
            }
        }
    }

    /// Runs with the answer from an earlier lookup when there is one, which saves looking up again.
    fn run_known(&self, args: &[String], link: &str, known: Option<&Path>, mut on_line: impl FnMut(&str)) -> Result<(), JobError> {
        if let Some(file) = known {
            let saved = [args, &strings(&["--load-info-json", &file.to_string_lossy()])].concat();
            match self.run(&saved, &mut on_line) {
                // The saved answer goes out of date after some hours, so look the video up again.
                Err(JobError::Failed(_)) => {}
                other => return other,
            }
        }
        self.run(&[args, &strings(&["--", link])].concat(), on_line)
    }

    /// Saves an .srt file next to each video. Tells whether at least one was saved.
    fn subtitles(&self, wanted: &WantedSubtitle, mut args: Vec<String>, link: &str, known: Option<&Path>, videos: &[PathBuf]) -> bool {
        let code = wanted.code.as_str();
        if !is_language(code) {
            return false;
        }
        let write = if wanted.auto { "--write-auto-subs" } else { "--write-subs" };
        args.extend(strings(&["--skip-download", write, "--sub-langs", code, "--sub-format", "srt/vtt/best", "--convert-subs", "srt"]));
        // yt-dlp can fail on one video of a post and still save the others, so the files decide.
        let _ = self.run_known(&args, link, known, |_| {});
        let mut saved = false;
        for video in videos {
            let Some(stem) = video.file_stem().map(|s| s.to_string_lossy().into_owned()) else { continue };
            let file = video.with_file_name(format!("{stem}.{code}.srt"));
            // Players know "en", but not YouTube's "en-orig".
            let ok = match code.strip_suffix("-orig") {
                Some(short) => fs::rename(&file, video.with_file_name(format!("{stem}.{short}.srt"))).is_ok(),
                None => file.is_file(),
            };
            saved |= ok;
        }
        saved
    }

    pub fn update(&self) -> Result<(), Failure> {
        Ok(self.run(&strings(&["--ignore-config", "-U"]), |_| {})?)
    }

    pub fn cancel(&self) {
        self.job.cancel();
    }

    pub fn close(&self) {
        self.job.cancel();
        self.find.cancel();
        let _ = fs::remove_dir_all(&self.found_dir);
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

fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric())
}

/// yt-dlp reads language codes as search patterns, so only plain ones may pass.
fn is_language(code: &str) -> bool {
    code != "all" && code.starts_with(|c: char| c.is_ascii_alphanumeric()) && code.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
}

fn read_subtitles(v: &Value) -> Vec<Subtitle> {
    let all = |key: &str| v[key].as_object().into_iter().flatten().filter(|(code, _)| is_language(code) && *code != "live_chat");
    let make = |code: &String, formats: &Value, auto| Subtitle {
        code: code.clone(),
        name: formats[0]["name"].as_str().unwrap_or_default().to_owned(),
        auto,
    };
    let mut list: Vec<Subtitle> = all("subtitles").map(|(code, formats)| make(code, formats, false)).collect();
    // YouTube also lists its automatic subtitles translated to every language, but refuses to
    // hand those out. Only the ones in the video's own language work.
    list.extend(all("automatic_captions").filter(|(code, _)| code.ends_with("-orig")).map(|(code, formats)| make(code, formats, true)));
    list
}

fn is_on(link: &str, site: &str) -> bool {
    let url = Url::parse(link).ok();
    let host = url.as_ref().and_then(Url::host_str).unwrap_or_default();
    host.strip_suffix(site).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// Sound on its own is the smaller download. On TikTok, though, that is only the background song,
/// so there the sound is taken from the video.
fn sound_format(link: &str) -> &'static str {
    if is_on(link, "tiktok.com") {
        "b/ba"
    } else {
        "ba/b"
    }
}

/// The file name without its ending. YouTube titles are clear enough on their own, but other sites
/// give many posts the same title ("Video by name"), so those need the post's id as well.
fn file_name(link: &str, room: usize) -> String {
    if is_on(link, "youtu.be") || is_on(link, "youtube.com") {
        format!("%(title).{}B", room.min(150))
    } else {
        // The id needs some room too, and on some sites it is very long.
        let title = room.saturating_sub(45).clamp(10, 120);
        format!("%(title).{title}B [%(id).{}B]", room.saturating_sub(title + 3))
    }
}

/// Windows sees no difference between capital and small letters in file names.
fn name_key(file: &Path) -> PathBuf {
    file.with_file_name(file.file_name().unwrap_or_default().to_string_lossy().to_lowercase())
}

const LONG_FOLDER: &str = "The path of the save folder is too long. Choose another folder.";

/// How long a file name may be. Windows allows 259 signs for the whole path, and unfinished files
/// have longer endings than finished ones. None when there is no room for a useful name.
fn name_room(folders: &[&Path]) -> Option<usize> {
    let longest = folders.iter().map(|f| f.to_string_lossy().encode_utf16().count()).max()?;
    259usize.checked_sub(longest + 1 + 40).filter(|room| *room >= 20)
}

fn qualities(formats: &[&Value]) -> Vec<u64> {
    let mut all: Vec<u64> = formats
        .iter()
        .filter(|f| f["vcodec"] != "none")
        .filter_map(|f| match (f["width"].as_u64(), f["height"].as_u64()) {
            (Some(w), Some(h)) => Some(w.min(h)),
            (None, h) => h,
            _ => None,
        })
        .filter(|h| *h > 0)
        .collect();
    all.sort_unstable_by(|a, b| b.cmp(a));
    all.dedup();
    // Hide the tiny ones when there is something better.
    if all.first().is_some_and(|best| *best >= 360) {
        all.retain(|h| *h >= 360);
    }
    all
}

const NO_CHANNELS: &str =
    "MMGrab cannot download whole channels, or playlists from this site. Paste the link of one video or a YouTube playlist.";
const PLAYLIST_ALONE: &str = "This is a playlist. Paste its link on its own to add all its videos.";

/// None when this is not a YouTube playlist.
fn read_playlist(v: &Value) -> Option<Result<Playlist, Failure>> {
    let entries = v["entries"].as_array()?;
    let is_list = v["webpage_url"].as_str().and_then(|u| Url::parse(u).ok()).is_some_and(|u| u.query_pairs().any(|(k, _)| k == "list"));
    if v["_type"] != "playlist" || v["extractor_key"] != "YoutubeTab" || !is_list {
        return None;
    }
    let text = |v: &Value, key: &str| v[key].as_str().unwrap_or_default().to_owned();
    let videos: Vec<PlaylistVideo> = entries
        .iter()
        .map(|e| PlaylistVideo { url: text(e, "url"), title: text(e, "title") })
        .filter(|e| check_url(&e.url).is_ok() && !matches!(e.title.as_str(), "" | "[Private video]" | "[Deleted video]"))
        .collect();
    if videos.is_empty() {
        return Some(Err(Failure::new("There are no videos to download in this playlist.")));
    }
    Some(Ok(Playlist {
        title: text(v, "title"),
        author: text(v, "channel"),
        skipped: entries.len() - videos.len(),
        total: v["playlist_count"].as_u64().unwrap_or(entries.len() as u64),
        videos,
    }))
}

/// Makes a playlist's name safe to use as a folder name on Windows.
fn folder_name(name: &str) -> String {
    // yt-dlp fills in %NAME% and $NAME in folders, so those signs go too.
    let clean: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*%$".contains(c) { '_' } else { c }).take(80).collect();
    not_reserved(&clean, "Playlist")
}

/// Makes a chosen file name safe, with the same look-alike signs yt-dlp uses in its own names.
fn clean_name(name: &str) -> String {
    let swap = |c: char| "<>:\"/\\|?*%$".chars().position(|bad| bad == c).and_then(|i| "＜＞：＂⧸⧹｜？＊％＄".chars().nth(i)).unwrap_or(c);
    let clean: String = name.chars().filter(|c| !c.is_control()).map(swap).take(120).collect();
    not_reserved(&clean, "Video")
}

/// Windows does not allow some names, nor a dot or space at the end.
fn not_reserved(name: &str, empty: &str) -> String {
    let clean = name.trim().trim_end_matches(['.', ' ']);
    let base = clean.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let numbered = |p: &str| base.strip_prefix(p).is_some_and(|n| n.len() == 1 && n != "0" && n.parse::<u8>().is_ok());
    if clean.is_empty() {
        empty.into()
    } else if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT") {
        format!("_{clean}")
    } else {
        clean.into()
    }
}

fn read_video(v: &Value, link: &str) -> Result<Video, Failure> {
    // One post can hold several videos. Those come with all their details; the videos of a real
    // playlist or channel are only links.
    let videos: Vec<&Value> = if v["_type"] == "playlist" {
        let entries: Vec<&Value> = v["entries"].as_array().into_iter().flatten().filter(|e| !e.is_null()).collect();
        if entries.iter().any(|e| e["_type"].as_str().is_some_and(|t| t.starts_with("url"))) {
            return Err(Failure::new(NO_CHANNELS));
        }
        entries
    } else {
        vec![v]
    };
    let Some(first) = videos.first() else {
        return Err(Failure::new("There is no video in this post."));
    };
    if videos.iter().any(|v| v["_type"] == "playlist") {
        return Err(Failure::new(NO_CHANNELS));
    }
    if videos.iter().any(|v| v["is_live"] == true) {
        return Err(Failure::new("This is a live stream. Try again once it has ended."));
    }
    let find = |v: &Value, keys: &[&str]| keys.iter().find_map(|k| v[*k].as_str().filter(|s| !s.is_empty())).map(str::to_owned);
    let text = |keys: &[&str]| find(v, keys).or_else(|| find(first, keys)).unwrap_or_default();
    let formats: Vec<&Value> = videos.iter().filter_map(|v| v["formats"].as_array()).flatten().collect();
    // Sites often leave the codecs out, so only "none" means it is missing for sure.
    let has = |codec: &str| formats.is_empty() || formats.iter().any(|f| f[codec] != "none");
    let page = text(&["webpage_url"]);
    let title = text(&["title"]);
    Ok(Video {
        url: if page.is_empty() { link.to_owned() } else { check_url(&page)? },
        title: if title.is_empty() { "Untitled".into() } else { title },
        author: text(&["uploader", "channel"]),
        duration: if videos.len() == 1 { first["duration"].as_f64().unwrap_or(0.0) } else { 0.0 },
        thumbnail: text(&["thumbnail"]),
        count: videos.len(),
        has_video: has("vcodec"),
        has_audio: has("acodec"),
        heights: qualities(&formats),
        subtitles: read_subtitles(first),
    })
}

impl Progress {
    fn stage(stage: &'static str) -> Self {
        Self { stage, item: 0, count: 0, percent: None, speed: 0.0, eta: 0.0 }
    }
}

fn read_progress(line: &str) -> Option<Progress> {
    if line.starts_with("POST|") {
        return Some(Progress::stage("finishing"));
    }
    let parts: Vec<&str> = line.strip_prefix("PROG|")?.split('|').collect();
    let [item, count, vcodec, done, total, estimate, speed, eta] = parts[..] else { return None };
    // Unknown values arrive as "NA".
    let num = |s: &str| s.parse::<f64>().ok().filter(|n| n.is_finite()).unwrap_or(0.0);
    let size = if num(total) > 0.0 { num(total) } else { num(estimate) };
    Some(Progress {
        stage: if vcodec == "none" { "audio" } else { "video" },
        item: num(item) as u32,
        count: num(count) as u32,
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
    if has(&["no space left", "winerror 112]", "errno 28]"]) {
        "The disk is full."
    } else if has(&["winerror 206]", "file name too long"]) {
        LONG_FOLDER
    } else if has(&["access is denied", "permission denied", "winerror 5]", "errno 13]"]) {
        "MMGrab may not save in this folder. Choose another folder."
    } else if has(&["unsupported url"]) {
        "No downloadable media was found at this link."
    } else if has(&["private video"]) {
        "This video is private."
    } else if has(&["blocked from accessing"]) {
        "This post is blocked for your connection or country."
    } else if has(&["no video in this", "no video could be found", "there is no video"]) {
        "There is no video in this post."
    } else if has(&["audio codec", "does not contain any stream"]) {
        "This video has no sound, so there is nothing to save as MP3."
    } else if has(&["not a bot"]) {
        "YouTube is asking for a sign-in to prove you are not a bot. Try again later."
    } else if has(&["logged-in", "logged in", "log in", "login", "sign in", "authentication", "--cookies", "http error 401"]) {
        "This needs a sign-in on the site. MMGrab can only download public posts."
    } else if has(&["unable to extract", "please report this issue"]) {
        "MMGrab could not read this page. Paste the link of one post. If it still fails, try \"Update downloader\" in Settings."
    } else if has(&["getaddrinfo", "timed out", "unable to connect", "failed to establish", "connection aborted", "connection reset", "winerror 100"]) {
        "Could not connect. Check your internet connection."
    } else if has(&["http error 400", "http error 404", "http error 410", "does not exist"]) {
        "Nothing was found at this link. Check that it is complete."
    } else if has(&["http error 429"]) {
        "The site has had too many requests from your connection. Try again later."
    } else if has(&["http error 5"]) {
        "The site has a problem right now. Try again later."
    } else if has(&["http error 403", "signature", "nsig"]) {
        "The site refused the download. Try \"Update downloader\" in Settings, then try again."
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
        let p = read_progress("PROG|2|3|none|50|NA|200|10.5|NA").unwrap();
        assert_eq!(p, Progress { stage: "audio", item: 2, count: 3, percent: Some(25.0), speed: 10.5, eta: 0.0 });
        assert_eq!(read_progress("PROG|NA|NA|avc1|50|NA|NA|NA|NA").unwrap().percent, None);
        assert_eq!(read_progress("POST|").unwrap().stage, "finishing");
        assert_eq!(read_progress("anything else"), None);
    }

    #[test]
    fn videos_and_playlists() {
        let v = json!({ "title": "T", "channel": "C", "webpage_url": "https://x.test/1", "duration": 5,
            "formats": [{ "vcodec": "none", "height": 9999 }, { "vcodec": "avc1", "height": 720, "acodec": "none" },
            { "vcodec": "avc1", "height": 144 }] });
        let video = read_video(&v, "https://x.test/").unwrap();
        assert_eq!((video.heights, video.author.as_str(), video.count), (vec![720], "C", 1));
        let list = json!({ "_type": "playlist", "entries": [{ "_type": "url", "url": "https://x.test/1" }] });
        assert!(read_video(&list, "https://x.test/").err().unwrap().error.contains("playlists from this site"));
        assert!(read_video(&json!({ "_type": "playlist", "entries": [] }), "https://x.test/").is_err());
    }

    #[test]
    fn playlists() {
        let list = json!({ "_type": "playlist", "extractor_key": "YoutubeTab", "title": "P", "channel": "C", "playlist_count": 3,
            "webpage_url": "https://www.youtube.com/playlist?list=PL1", "entries": [
            { "_type": "url", "url": "https://www.youtube.com/watch?v=1", "title": "One" },
            { "_type": "url", "url": "https://www.youtube.com/watch?v=2", "title": null },
            { "_type": "url", "url": "https://www.youtube.com/watch?v=3", "title": "[Private video]" }] });
        let p = read_playlist(&list).unwrap().unwrap();
        assert_eq!((p.videos.len(), p.skipped, p.total, p.videos[0].title.as_str()), (1, 2, 3, "One"));
        let channel = json!({ "_type": "playlist", "extractor_key": "YoutubeTab", "webpage_url": "https://www.youtube.com/@a",
            "entries": [{ "_type": "playlist", "title": "Videos" }] });
        assert!(read_playlist(&channel).is_none());
        assert!(read_video(&channel, "https://www.youtube.com/@a").is_err());
        assert!(read_playlist(&json!({ "title": "one video" })).is_none());
    }

    #[test]
    fn subtitle_lists() {
        let v = json!({
            "subtitles": { "ar": [{ "name": "Arabic" }], "live_chat": [{}], ".*": [{}] },
            "automatic_captions": { "ar": [{ "name": "Arabic" }], "en-orig": [{ "name": "English (Original)" }] } });
        let list: Vec<_> = read_subtitles(&v).into_iter().map(|s| (s.code, s.auto)).collect();
        assert_eq!(list, [("ar".to_owned(), false), ("en-orig".to_owned(), true)]);
        assert!(read_subtitles(&json!({})).is_empty());
        assert!(is_language("zh-Hans") && !is_language("all") && !is_language("-en") && !is_language("a,b") && !is_language(""));
    }

    #[test]
    fn folder_names() {
        assert_eq!(folder_name("Maths: 50% off / $HOME?"), "Maths_ 50_ off _ _HOME_");
        assert_eq!(folder_name("قائمة تشغيل"), "قائمة تشغيل");
        assert_eq!(folder_name(".. "), "Playlist");
        assert_eq!((folder_name("con"), folder_name("COM1.x"), folder_name("Computer")), ("_con".into(), "_COM1.x".into(), "Computer".into()));
        assert_eq!(folder_name(&"a".repeat(200)).len(), 80);
    }

    #[test]
    fn chosen_names() {
        assert_eq!(clean_name(" My trip: 50% / 2? "), "My trip： 50％ ⧸ 2？");
        assert_eq!((clean_name("..."), clean_name("nul")), ("Video".into(), "_nul".into()));
        let dir = std::env::temp_dir().join(format!("mmgrab-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Old.mp4"), "").unwrap();
        let yt = YtDlp::new(PathBuf::new());
        let name = |n: &str, ext: &str, owner: &str| yt.free_name(&dir, n, ext, owner);
        assert_eq!(name("Old", "mp4", "a"), "Old (2)");
        assert_eq!(name("Old", "mp3", "a"), "Old");
        assert_eq!((name("New", "mp4", "a"), name("new", "mp4", "b"), name("New", "mp4", "a")), ("New".into(), "new (2)".into(), "New".into()));
        // A file that is known to come from another link is not this video.
        yt.names.lock().unwrap().insert(name_key(&dir.join("OLD.mp4")), "https://a/1 mp4 None".into());
        assert!(yt.is_other(&dir.join("Old.mp4"), "https://a/12", None) && !yt.is_other(&dir.join("Old.mp4"), "https://a/1", None));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn discards_only_its_own_files() {
        let dir = std::env::temp_dir().join(format!("mmgrab-parts-{}", std::process::id()));
        let (one, two, other) = (dir.join(UNFINISHED).join("one"), dir.join(UNFINISHED).join("two"), dir.join("other"));
        for d in [&one, &two, &other] {
            fs::create_dir_all(d).unwrap();
            fs::write(d.join("x.part"), "").unwrap();
        }
        let yt = YtDlp::new(PathBuf::new());
        yt.restore(&json!({ "parts": { "one": one, "two": two, "other": other, "..": dir.join(UNFINISHED).join("..") } }));
        for id in ["one", "other", "..", "unknown"] {
            yt.discard(id);
        }
        assert!(!one.exists() && two.exists() && other.exists());
        assert_eq!(yt.remember()["parts"], json!({ "two": two }));
        yt.discard("two");
        assert!(!dir.join(UNFINISHED).exists() && other.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn posts_from_other_sites() {
        // Tall videos count by their width.
        let tall = json!({ "formats": [{ "width": 1080, "height": 1920 }, { "width": 576, "height": 1024 }] });
        assert_eq!(read_video(&tall, "https://x.test/").unwrap().heights, [1080, 576]);
        let sound = json!({ "formats": [{ "vcodec": "none", "acodec": "mp4a" }] });
        let sound = read_video(&sound, "https://x.test/").unwrap();
        assert!(!sound.has_video && sound.has_audio && sound.heights.is_empty());
        let one = json!({ "title": "A", "duration": 9, "formats": [{ "height": 640, "acodec": "none" }] });
        let post = json!({ "_type": "playlist", "title": "Post", "entries": [one, one] });
        let post = read_video(&post, "https://x.test/p").unwrap();
        assert_eq!((post.count, post.title.as_str(), post.has_audio, post.duration), (2, "Post", false, 0.0));
    }

    #[test]
    fn file_names() {
        assert_eq!(file_name("https://www.youtube.com/watch?v=a", 200), "%(title).150B");
        assert_eq!(file_name("https://www.youtube.com/watch?v=a", 50), "%(title).50B");
        assert_eq!(file_name("https://www.instagram.com/p/a/", 200), "%(title).120B [%(id).77B]");
        assert!(file_name("https://notyoutube.com/a", 20).contains("%(id).7B"));
        assert_eq!(name_room(&[Path::new("C:\\a"), Path::new(&"é".repeat(100))]), Some(118));
        assert_eq!(name_room(&[Path::new(&"a".repeat(199))]), None);
        assert_eq!(sound_format("https://www.tiktok.com/@a/video/1"), "b/ba");
        assert_eq!(sound_format("https://youtu.be/a"), "ba/b");
    }

    #[test]
    fn messages() {
        assert_eq!(friendly("WARNING: x\nERROR: [youtube] abc: Private video. Sign in"), "This video is private.");
        assert!(friendly("ERROR: [Reddit] a: Account authentication is required. Use --cookies").contains("sign-in"));
        assert!(friendly("ERROR: [youtube:tab] PL1: Unable to download API page: HTTP Error 400: Bad Request").contains("Nothing was found"));
        assert_eq!(friendly("ERROR: Unable to create directory: [WinError 5] Access is denied: 'C:\\\\login'"), "MMGrab may not save in this folder. Choose another folder.");
        assert!(friendly("ERROR: [generic] v: Unable to download webpage: HTTP Error 503: Service Unavailable").contains("problem right now"));
        assert!(friendly("ERROR: [generic] v: Failed to establish a new connection: [WinError 10061] refused").contains("Could not connect"));
        assert_eq!(friendly("ERROR: [x] odd problem"), "odd problem");
        assert_eq!(friendly(""), "Something went wrong.");
    }
}
