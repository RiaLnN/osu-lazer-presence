use discord_rich_presence::{DiscordIpc, DiscordIpcClient, activity};
use std::{
    collections::HashMap,
    env, error,
    io::{self, BufRead, Read, Write},
    os::unix::net::UnixStream,
    time,
};

const APP_ID: &str = "1571586679452598322";
const OSU_CLASS: &str = "sh.ppy.osu";

#[allow(dead_code)]
struct BeatmapMeta {
    beatmap_id: u64,
    cover_url: String,
    stars: f64,
    bpm: f64,
    cs: f64,
    ar: f64,
    od: f64,
    length_secs: i64,
    mode: String,
}

#[derive(Debug, serde::Deserialize)]
struct HyprClient {
    class: String,
    address: String,
    title: String,
}

#[derive(PartialEq, Eq)]
enum CurrentActivity {
    Menu,
    Playing {
        raw_title: String,
        song_title: String,
        diff: String,
    },
}

impl CurrentActivity {
    fn from_window_title(title: &str) -> Self {
        let Some(map_part) = title.strip_prefix("osu! - ") else {
            return Self::Menu;
        };

        let (song_title, diff_raw) = map_part.rsplit_once('[').unwrap_or((map_part, ""));
        let diff = diff_raw.strip_suffix(']').unwrap_or(diff_raw).trim();

        Self::Playing {
            raw_title: map_part.to_string(),
            song_title: song_title.trim().to_string(),
            diff: diff.to_string(),
        }
    }
}

fn get_stream(socket: &str) -> io::Result<UnixStream> {
    let runtime_dir =
        env::var("XDG_RUNTIME_DIR").map_err(|e| io::Error::new(io::ErrorKind::NotFound, e))?;
    let sig = env::var("HYPRLAND_INSTANCE_SIGNATURE")
        .map_err(|e| io::Error::new(io::ErrorKind::NotFound, e))?;
    let socket_path = format!("{runtime_dir}/hypr/{sig}/{socket}");

    UnixStream::connect(socket_path)
}

fn strip_addr_prefix(addr: &str) -> String {
    addr.strip_prefix("0x").unwrap_or(addr).to_string()
}

fn get_osu_window() -> Option<(String, String)> {
    let mut stream = get_stream(".socket.sock").ok()?;
    stream.write_all(b"j/clients").ok()?;

    let mut response = String::new();
    stream.read_to_string(&mut response).ok()?;

    let clients: Vec<HyprClient> = serde_json::from_str(&response).ok()?;
    clients
        .into_iter()
        .find(|c| c.class.eq_ignore_ascii_case(OSU_CLASS))
        .map(|c| (strip_addr_prefix(&c.address), c.title))
}

fn fetch_beatmap_meta(query: &str, diff: &str) -> Option<BeatmapMeta> {
    let mut resp = ureq::get("https://catboy.best/api/v2/search")
        .header("User-Agent", "osu_activity/0.1")
        .query("q", query)
        .query("limit", "1")
        .call()
        .ok()?;

    let body = resp.body_mut().read_to_string().ok()?;
    let json: serde_json::Value = serde_json::from_str(&body).ok()?;

    let set = json.as_array()?.first()?;
    let set_id = set.get("id")?.as_u64()?;
    let beatmaps = set.get("beatmaps")?.as_array()?;

    let bm = beatmaps
        .iter()
        .find(|bm| bm.get("version").and_then(|v| v.as_str()) == Some(diff))
        .or_else(|| beatmaps.first())?;

    Some(BeatmapMeta {
        beatmap_id: bm.get("id")?.as_u64()?,
        cover_url: format!("https://assets.ppy.sh/beatmaps/{set_id}/covers/list.jpg"),
        stars: bm.get("difficulty_rating")?.as_f64()?,
        bpm: bm.get("bpm")?.as_f64()?,
        cs: bm.get("cs")?.as_f64()?,
        ar: bm.get("ar")?.as_f64()?,
        od: bm.get("accuracy")?.as_f64()?,
        length_secs: bm.get("total_length")?.as_i64()?,
        mode: bm.get("mode")?.as_str()?.to_string(),
    })
}

fn ensure_discord(client: &mut DiscordIpcClient, connected: &mut bool) -> bool {
    if !*connected {
        *connected = client.connect().is_ok();
    }
    *connected
}

fn reset_discord(client: &mut DiscordIpcClient, connected: &mut bool) {
    let _ = client.close();
    *client = DiscordIpcClient::new(APP_ID);
    *connected = false;
}

fn apply_activity(
    client: &mut DiscordIpcClient,
    discord_connected: &mut bool,
    last_activity: &mut Option<CurrentActivity>,
    cache: &mut HashMap<String, Option<BeatmapMeta>>,
    next: CurrentActivity,
) {
    if last_activity.as_ref() == Some(&next) {
        return;
    }

    if !ensure_discord(client, discord_connected) {
        return;
    }

    let res = match &next {
        CurrentActivity::Menu => {
            let act = activity::Activity::new()
                .activity_type(activity::ActivityType::Playing)
                .details("In Main Menu")
                .state("Selecting beatmap")
                .assets(
                    activity::Assets::new()
                        .large_image("osu_logo")
                        .large_text("osu!lazer"),
                );
            client.set_activity(act)
        }
        CurrentActivity::Playing {
            raw_title,
            song_title,
            diff,
        } => {
            let meta = cache
                .entry(raw_title.clone())
                .or_insert_with(|| fetch_beatmap_meta(song_title, diff));

            let mut act = activity::Activity::new()
                .activity_type(activity::ActivityType::Listening)
                .details(song_title)
                .state(if diff.is_empty() { "Playing" } else { diff });

            let stats_text;
            if let Some(meta) = meta {
                let now = time::SystemTime::now()
                    .duration_since(time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs() as i64;

                stats_text = format!(
                    "★ {:.2} • {:.0} BPM • CS {:.1} AR {:.1} OD {:.1}",
                    meta.stars, meta.bpm, meta.cs, meta.ar, meta.od
                );
                act = act
                    .assets(
                        activity::Assets::new()
                            .large_image(&meta.cover_url)
                            .large_text(&stats_text),
                    )
                    .timestamps(
                        activity::Timestamps::new()
                            .start(now)
                            .end(now + meta.length_secs),
                    );
            }

            client.set_activity(act)
        }
    };

    if res.is_err() {
        reset_discord(client, discord_connected);
        *last_activity = None;
    } else {
        *last_activity = Some(next);
    }
}

fn main() -> Result<(), Box<dyn error::Error>> {
    let mut client = DiscordIpcClient::new(APP_ID);
    let mut discord_connected = false;
    let mut last_activity: Option<CurrentActivity> = None;
    let mut meta_cache: HashMap<String, Option<BeatmapMeta>> = HashMap::new();

    let stream = get_stream(".socket2.sock")?;
    let reader = io::BufReader::new(stream);

    let mut osu_addr = if let Some((addr, title)) = get_osu_window() {
        let next = CurrentActivity::from_window_title(&title);
        apply_activity(
            &mut client,
            &mut discord_connected,
            &mut last_activity,
            &mut meta_cache,
            next,
        );
        Some(addr)
    } else {
        None
    };

    for line in reader.lines() {
        let line = line?;

        if let Some(rest) = line.strip_prefix("windowtitlev2>>")
            && let Some((addr, title)) = rest.split_once(',')
            && osu_addr.as_deref() == Some(addr)
        {
            let next = CurrentActivity::from_window_title(title);
            apply_activity(
                &mut client,
                &mut discord_connected,
                &mut last_activity,
                &mut meta_cache,
                next,
            );
        } else if let Some(rest) = line.strip_prefix("openwindow>>") {
            let mut parts = rest.splitn(4, ',');
            if let (Some(addr), Some(_ws), Some(class), Some(title)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
                && class.eq_ignore_ascii_case(OSU_CLASS)
            {
                osu_addr = Some(addr.to_string());
                let next = CurrentActivity::from_window_title(title);
                apply_activity(
                    &mut client,
                    &mut discord_connected,
                    &mut last_activity,
                    &mut meta_cache,
                    next,
                );
            }
        } else if let Some(addr) = line.strip_prefix("closewindow>>")
            && osu_addr.as_deref() == Some(addr)
        {
            osu_addr = None;
            last_activity = None;
            if discord_connected && client.clear_activity().is_err() {
                reset_discord(&mut client, &mut discord_connected);
            }
        }
    }

    Ok(())
}
