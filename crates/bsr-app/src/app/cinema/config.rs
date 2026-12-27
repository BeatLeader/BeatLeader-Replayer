//! The video config and the video's source.

use bsr_shell_core::json::Json;
use bsr_shell_play::cinema::{self as c, Source, VideoSync};
use serde::Deserialize;
use serde_json::json;

use super::{force_environment, Reopen};
use crate::app::setting_keys as keys;
use crate::app::App;
use crate::net::{json, Cache, Reply};
use crate::video::Input;

#[derive(Default)]
pub(super) enum ConfigSearch {
    /// The session is not in yet.
    #[default]
    Waiting,
    /// The mirror's CONFIG_NAMES[i] asked for.
    Mirror(usize, u64),
    Zip(u64),
    Done,
}

/// Whether any difficulty of the map suggests or requires Cinema, and whether this one does.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct CinemaCapability {
    #[serde(deserialize_with = "json::flag")]
    any: bool,
    #[serde(deserialize_with = "json::opt_bool")]
    played: Option<bool>,
}

const NO_CONFIG: &str = "No video config for this map.";

impl App {
    /// The config: the map's files, the local folder, the mirror, the zip.
    pub(super) fn cinema_search_config(&mut self) {
        let capability =
            json::parse::<CinemaCapability>(self.player.map_cinema_capability().as_bytes());
        let any = capability.as_ref().is_some_and(|c| c.any);
        let own = c::CONFIG_NAMES
            .iter()
            .find_map(|name| self.player.map_extra_file(name).map(|bytes| (bytes, *name)));
        self.cinema.map = any || own.is_some();
        self.cinema.capability = capability;
        if !self.settings.truthy(keys::CINEMA_VIDEOS) {
            self.cinema.config_search = ConfigSearch::Done;
            self.cinema_status("Off.");
            return;
        }
        self.cinema_status("Looking for the video config…");
        let local_dir = self
            .load
            .as_ref()
            .and_then(|l| l.loader.local.as_ref().map(|m| m.dir.clone()));
        if let Some((bytes, name)) = own {
            self.cinema_found(bytes, "map", name);
        } else if let Some(dir) = local_dir {
            match c::CONFIG_NAMES.iter().find_map(|name| {
                std::fs::read(dir.join(name))
                    .ok()
                    .map(|bytes| (bytes, *name))
            }) {
                Some((bytes, name)) => self.cinema_found(bytes, "folder", name),
                None => {
                    self.cinema.config_search = ConfigSearch::Done;
                    self.cinema_status(NO_CONFIG);
                }
            }
        } else if any
            && self
                .load
                .as_ref()
                .is_some_and(|l| l.loader.folder_url.is_some())
        {
            self.cinema_next_mirror(0);
        } else {
            self.cinema.config_search = ConfigSearch::Done;
            self.cinema_status(NO_CONFIG);
        }
    }

    pub(super) fn cinema_config_reply(&mut self, reply: &Reply) -> bool {
        match self.cinema.config_search {
            ConfigSearch::Mirror(i, id) if id == reply.id => {
                match &reply.result {
                    Ok(bytes) => self.cinema_found(bytes.clone(), "mirror", c::CONFIG_NAMES[i]),
                    Err(_) => self.cinema_next_mirror(i + 1),
                }
                true
            }
            ConfigSearch::Zip(id) if id == reply.id => {
                self.cinema.config_search = ConfigSearch::Done;
                let entry = reply.result.as_ref().ok().and_then(|zip| {
                    let entries = bsr_format::zip::read_zip(zip).ok()?;
                    c::CONFIG_NAMES.iter().find_map(|name| {
                        entries
                            .iter()
                            .find(|e| e.name.eq_ignore_ascii_case(name))
                            .map(|e| (e.data.clone(), *name))
                    })
                });
                match entry {
                    Some((bytes, name)) => self.cinema_found(bytes, "beatsaver zip", name),
                    None => self.cinema_status(NO_CONFIG),
                }
                true
            }
            _ => false,
        }
    }

    fn cinema_next_mirror(&mut self, i: usize) {
        let folder = self.load.as_ref().and_then(|l| l.loader.folder_url.clone());
        if let (Some(folder), Some(name)) = (folder, c::CONFIG_NAMES.get(i)) {
            let id = self
                .net
                .get(&format!("{folder}{name}"), Cache::Mutable, false);
            self.cinema.config_search = ConfigSearch::Mirror(i, id);
            return;
        }
        // The BeatSaver zip, whole: its CDNs ignore ranges.
        let zip = self
            .load
            .as_ref()
            .and_then(|l| l.loader.cover_zips.first().cloned());
        match zip {
            Some(url) => {
                let id = self.net.get(&url, Cache::Immutable, false);
                self.cinema.config_search = ConfigSearch::Zip(id);
            }
            None => {
                self.cinema.config_search = ConfigSearch::Done;
                self.cinema_status(NO_CONFIG);
            }
        }
    }

    fn cinema_found(&mut self, bytes: Vec<u8>, from: &str, name: &str) {
        self.cinema.config_search = ConfigSearch::Done;
        let config = match c::parse_config(&bytes) {
            Ok(Some(config)) => config,
            Ok(None) => return self.cinema_status("The video config cannot be read."),
            Err(_) => return self.cinema_status("The video could not be set up."),
        };
        self.cinema.map = true;
        self.cinema.from = format!("{from}: {name}");
        self.event("cinema", json!({"config": from, "name": name}));
        self.cinema.config = Some(config.clone());
        if self
            .cinema
            .capability
            .as_ref()
            .is_some_and(|cap| cap.any && cap.played == Some(false))
        {
            return self
                .cinema_status("This difficulty has no video (another one of the map has).");
        }
        let Some((source, input)) = self.cinema_source(&config) else {
            if !force_environment(&config) {
                return self.cinema_status("The config names no video the viewer can play.");
            }
            self.cinema_start(false);
            return self.cinema_status("Environment changes only (no video).");
        };
        self.cinema.youtube = if let Source::Youtube { id, .. } = &source {
            Some(id.clone())
        } else {
            None
        };
        if self.cinema.youtube.is_some() {
            self.cinema_still_next(0);
        }
        self.cinema_start(true);
        let status = match &source {
            Source::Youtube { id, .. } => format!("YouTube video {id} (config: {from})."),
            _ => format!("Video file (config: {from})."),
        };
        self.cinema_status(&status);
        // No video decoder on this platform (Linux): nothing is downloaded; the frame rules run broken, the still shows.
        if let Some(why) = crate::video::NO_DECODER {
            self.cinema.no_decoder = true;
            self.cinema.sync = Some(VideoSync::new(self.cinema_clock()));
            let name = self.cinema_video_name();
            eprintln!("Cinema: the {name} cannot play here: {why}");
            self.event(
                "cinemaNoVideo",
                json!({"why": why, "video": name, "config": from}),
            );
            return self.cinema_status(&format!(
                "The {name} cannot play: {why} (the thumbnail shows)."
            ));
        }
        match (input, &source) {
            (Some(input), _) => {
                if let Input::File(path) = &input {
                    self.cinema.reopen = Some(Reopen::File(path.clone()));
                }
                self.cinema_play(input)
            }
            (None, Source::Youtube { url, .. } | Source::File(url)) => {
                self.cinema.reopen = Some(Reopen::Url(url.clone()));
                self.cinema_stream(&url.clone());
            }
            _ => {}
        }
    }

    /// The first source the viewer can play, with its file when it is one.
    fn cinema_source(&self, config: &Json) -> Option<(Source, Option<Input>)> {
        let local = self
            .load
            .as_ref()
            .and_then(|l| l.loader.local.as_ref().map(|m| m.dir.clone()));
        let quality = self
            .settings
            .get(keys::CINEMA_QUALITY)
            .cloned()
            .unwrap_or(Json::Null);
        let debug = c::DebugParams {
            video: self.opts.cinema_video.clone(),
            youtube_id: self.opts.cinema_yt.clone(),
            proxy: self.opts.cinema_proxy.clone(),
        };
        for source in c::sources_with(config, local.is_some(), &quality, &debug) {
            match source {
                Source::Local(names) => {
                    if let Some(path) = local
                        .as_ref()
                        .and_then(|dir| names.iter().map(|n| dir.join(n)).find(|p| p.is_file()))
                    {
                        return Some((
                            Source::Local(vec![path.display().to_string()]),
                            Some(Input::File(path)),
                        ));
                    }
                }
                // A test video's local path.
                Source::File(file)
                    if !file.starts_with("http://") && !file.starts_with("https://") =>
                {
                    let path = std::path::PathBuf::from(&file);
                    return Some((Source::File(file), Some(Input::File(path))));
                }
                source => return Some((source, None)),
            }
        }
        None
    }

    /// Decodes as it downloads; a far seek past the download asks for its bytes with a range request (unless
    /// --no-range-seek).
    pub(super) fn cinema_stream(&mut self, url: &str) {
        self.cinema.stream_url = Some(url.to_owned());
        self.cinema.stream_at = self.ms();
        self.cinema.stream_logged = false;
        let receiver = self.net.stream(url);
        let opener = (!self.opts.no_range_seek).then(|| self.net.opener(url));
        self.cinema_play(Input::Stream(
            receiver,
            opener.map(|o| -> crate::video::Opener { Box::new(o) }),
        ));
    }
}
