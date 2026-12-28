//! Native pure-Rust MPRIS2 D-Bus bridge via `zbus`.
//! Allows `playerctl`, Waybar, Hyprland media keys, and desktop notifications to control `ame`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::mpsc;
use zbus::connection::Builder as ConnBuilder;
use zbus::interface;
use zbus::zvariant::{ObjectPath, Value};

use crate::models::{LoopMode, Track};

#[derive(Debug, Clone)]
pub enum MprisCommand {
    Play,
    Pause,
    PlayPause,
    Stop,
    Next,
    Previous,
    SeekRelative(f64),
    SetPosition(f64),
    SetVolume(u8),
    SetShuffle(bool),
    SetLoop(LoopMode),
    Raise,
    Quit,
}

#[derive(Debug, Clone, Default)]
pub struct MprisSnapshot {
    pub track: Option<Track>,
    pub art_url: String,
    pub is_playing: bool,
    pub is_paused: bool,
    pub pos_us: i64,
    pub dur_us: i64,
    pub volume: f64,
    pub loop_mode: LoopMode,
    pub shuffled: bool,
}

struct MprisRoot {
    tx: mpsc::UnboundedSender<MprisCommand>,
}

#[interface(name = "org.mpris.MediaPlayer2")]
impl MprisRoot {
    fn raise(&self) {
        let _ = self.tx.send(MprisCommand::Raise);
    }

    fn quit(&self) {
        let _ = self.tx.send(MprisCommand::Quit);
    }

    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn identity(&self) -> &str {
        "ame"
    }

    #[zbus(property)]
    fn desktop_entry(&self) -> &str {
        "ame"
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        vec!["https".into(), "http".into()]
    }

    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        vec!["audio/webm".into(), "audio/mp4".into(), "audio/mpeg".into()]
    }
}

struct MprisPlayer {
    state: Arc<Mutex<MprisSnapshot>>,
    tx: mpsc::UnboundedSender<MprisCommand>,
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl MprisPlayer {
    fn next(&self) {
        let _ = self.tx.send(MprisCommand::Next);
    }

    fn previous(&self) {
        let _ = self.tx.send(MprisCommand::Previous);
    }

    fn pause(&self) {
        let _ = self.tx.send(MprisCommand::Pause);
    }

    fn play_pause(&self) {
        let _ = self.tx.send(MprisCommand::PlayPause);
    }

    fn stop(&self) {
        let _ = self.tx.send(MprisCommand::Stop);
    }

    fn play(&self) {
        let _ = self.tx.send(MprisCommand::Play);
    }

    fn seek(&self, offset_us: i64) {
        let _ = self
            .tx
            .send(MprisCommand::SeekRelative(offset_us as f64 / 1_000_000.0));
    }

    fn set_position(&self, _track_id: ObjectPath<'_>, position_us: i64) {
        let _ = self
            .tx
            .send(MprisCommand::SetPosition(position_us.max(0) as f64 / 1_000_000.0));
    }

    #[zbus(property)]
    fn playback_status(&self) -> String {
        let st = self.state.lock().unwrap();
        if st.is_playing && !st.is_paused {
            "Playing".to_string()
        } else if st.is_playing && st.is_paused {
            "Paused".to_string()
        } else {
            "Stopped".to_string()
        }
    }

    #[zbus(property)]
    fn loop_status(&self) -> String {
        let st = self.state.lock().unwrap();
        match st.loop_mode {
            LoopMode::LoopOne => "Track".to_string(),
            LoopMode::LoopAll => "Playlist".to_string(),
            LoopMode::Off | LoopMode::StopAfterOne => "None".to_string(),
        }
    }

    #[zbus(property)]
    fn set_loop_status(&self, status: &str) {
        let mode = match status {
            "Track" => LoopMode::LoopOne,
            "Playlist" => LoopMode::LoopAll,
            _ => LoopMode::Off,
        };
        let _ = self.tx.send(MprisCommand::SetLoop(mode));
    }

    #[zbus(property)]
    fn shuffle(&self) -> bool {
        self.state.lock().unwrap().shuffled
    }

    #[zbus(property)]
    fn set_shuffle(&self, val: bool) {
        let _ = self.tx.send(MprisCommand::SetShuffle(val));
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.state.lock().unwrap().volume
    }

    #[zbus(property)]
    fn set_volume(&self, vol: f64) {
        let v = (vol.clamp(0.0, 1.0) * 100.0).round() as u8;
        let _ = self.tx.send(MprisCommand::SetVolume(v));
    }

    #[zbus(property)]
    fn position(&self) -> i64 {
        self.state.lock().unwrap().pos_us
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, Value<'static>> {
        let st = self.state.lock().unwrap();
        let mut map: HashMap<String, Value<'static>> = HashMap::new();
        if let Some(ref tr) = st.track {
            let tid: String = tr
                .id
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            let op = format!("/org/mpris/MediaPlayer2/Track/{}", if tid.is_empty() { "current" } else { &tid });
            if let Ok(path) = ObjectPath::try_from(op) {
                map.insert("mpris:trackid".to_string(), Value::from(path));
            }
            if st.dur_us > 0 {
                map.insert("mpris:length".to_string(), Value::from(st.dur_us));
            }
            if !st.art_url.is_empty() {
                map.insert("mpris:artUrl".to_string(), Value::from(st.art_url.clone()));
            }
            map.insert("xesam:title".to_string(), Value::from(tr.title.clone()));
            map.insert(
                "xesam:artist".to_string(),
                Value::from(vec![tr.artist.clone()]),
            );
            if !tr.album.is_empty() {
                map.insert("xesam:album".to_string(), Value::from(tr.album.clone()));
            }
        }
        map
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}

#[derive(Clone)]
pub struct MprisHandle {
    state: Arc<Mutex<MprisSnapshot>>,
    notify_tx: mpsc::UnboundedSender<()>,
}

impl MprisHandle {
    pub fn spawn(
        enabled: bool,
    ) -> (Self, mpsc::UnboundedReceiver<MprisCommand>) {
        let state = Arc::new(Mutex::new(MprisSnapshot::default()));
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<MprisCommand>();
        let (notify_tx, mut notify_rx) = mpsc::unbounded_channel::<()>();

        if enabled {
            let st_srv = state.clone();
            let tx_srv = cmd_tx.clone();
            tokio::spawn(async move {
                let conn_res = ConnBuilder::session()
                    .and_then(|b| b.name("org.mpris.MediaPlayer2.ame"))
                    .and_then(|b| b.serve_at("/org/mpris/MediaPlayer2", MprisRoot { tx: tx_srv.clone() }))
                    .and_then(|b| {
                        b.serve_at(
                            "/org/mpris/MediaPlayer2",
                            MprisPlayer {
                                state: st_srv,
                                tx: tx_srv,
                            },
                        )
                    });
                let Ok(builder) = conn_res else {
                    return;
                };
                let Ok(conn) = builder.build().await else {
                    return;
                };
                let Ok(iface_ref) = conn
                    .object_server()
                    .interface::<_, MprisPlayer>("/org/mpris/MediaPlayer2")
                    .await
                else {
                    return;
                };
                while notify_rx.recv().await.is_some() {
                    let emitter = iface_ref.signal_emitter();
                    let p = iface_ref.get().await;
                    let _ = p.playback_status_changed(emitter).await;
                    let _ = p.metadata_changed(emitter).await;
                    let _ = p.volume_changed(emitter).await;
                    let _ = p.loop_status_changed(emitter).await;
                    let _ = p.shuffle_changed(emitter).await;
                }
            });
        }

        (Self { state, notify_tx }, cmd_rx)
    }

    pub fn update(&self, snap: MprisSnapshot, emit_signal: bool) {
        *self.state.lock().unwrap() = snap;
        if emit_signal {
            let _ = self.notify_tx.send(());
        }
    }
}
