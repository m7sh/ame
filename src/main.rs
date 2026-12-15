mod app;
mod audio_cache;
mod audio_engine;
mod equalizer;
mod integrations;
mod lyrics;
mod models;
mod player;
mod spectrum;
mod storage;
mod stream_resolver;
mod theme;
mod ui;
mod ytmusic;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(first) = args.first() {
        match first.as_str() {
            "--help" | "-h" => {
                println!(
                    "ame {} — fast Rust YouTube Music TUI player (CBRPNKD Oxide & Walzer Studio)\n\n\
                     Usage:\n  ame                  Launch player\n  ame --version        Show version\n  ame --help, -h       Show help",
                    env!("CARGO_PKG_VERSION")
                );
                return Ok(());
            }
            "--version" | "-V" => {
                println!("ame {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--update" | "update" => {
                let exe_dir = std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().and_then(|d| d.parent()).and_then(|d| d.parent()).map(|d| d.to_path_buf()));
                if let Some(dir) = exe_dir {
                    let sh = dir.join("update.sh");
                    if sh.exists() {
                        let status = std::process::Command::new("bash").arg(sh).args(&args[1..]).status()?;
                        std::process::exit(status.code().unwrap_or(0));
                    }
                }
            }
            "--uninstall" | "uninstall" => {
                let exe_dir = std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().and_then(|d| d.parent()).and_then(|d| d.parent()).map(|d| d.to_path_buf()));
                if let Some(dir) = exe_dir {
                    let sh = dir.join("uninstall.sh");
                    if sh.exists() {
                        let status = std::process::Command::new("bash").arg(sh).args(&args[1..]).status()?;
                        std::process::exit(status.code().unwrap_or(0));
                    }
                }
            }
            _ => {}
        }
    }

    app::run_app().await
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use crate::audio_engine::{EqFilterChain, FFT_SIZE, OpusSafeDecoder, SPECTRUM_BANDS, SpectrumAnalyzer};
    use crate::equalizer::{compute_preamp_db, get_eq_preset, next_eq_preset_id};
    use crate::lyrics::{active_lyric_index, active_word_index, parse_enhanced_lrc, parse_lrc, parse_ttml};
    use crate::models::{
        AppSettings, ArtistStat, LoopMode, SongCredit, SongInfo, StatsSummary, Track, TrackStat,
        format_seconds, parse_duration_str,
    };
    use crate::theme::{ThemeManager, beatline_theme, oxide_theme, walzer_theme};
    use crate::ui::render::draw_ui;
    use crate::ui::{ModalMode, SidePanelMode, UiAppState, ViewId};

    #[test]
    fn test_lyrics_closed_by_default_and_revamped_bento_renders() {
        let mut st = UiAppState::new(AppSettings::default());
        assert_eq!(st.side_panel, SidePanelMode::None);
        st.active_view = ViewId::NowPlaying;
        st.current_track = Some(Track {
            id: "t1".into(),
            title: "Resonance".into(),
            artist: "HOME".into(),
            album: "Odyssey".into(),
            duration: "03:32".into(),
            duration_seconds: 212,
            ..Default::default()
        });
        st.is_playing = true;
        st.pos = 24.5;
        st.duration = 212.0;
        st.anim.tick(true, false, 24.5, 212.0, 1.0);
        st.anim.push_levels(-2.4, -3.1);

        let backend = TestBackend::new(150, 42);
        let mut term = Terminal::new(backend).unwrap();
        let tm = ThemeManager::new("beatline");
        term.draw(|f| draw_ui(f, &mut st, &tm.current_theme)).unwrap();

        let buf = term.backend().buffer();
        let text: String = buf
            .content()
            .chunks(150)
            .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("TAPE DECK"));
        assert!(text.contains("SIGNAL · CH 01"));
        assert!(text.contains("03 · ARRANGEMENT"));
        assert!(text.contains("VU Meters"));
        assert!(text.contains("Live Spectrum Visualizer"));
        assert!(!text.contains("Fetching synced lyrics"));
    }

    #[test]
    fn test_revamped_player_bar_and_3pane_chrome_renders_cleanly() {
        let mut st = UiAppState::new(AppSettings::default());
        st.active_view = ViewId::Search;
        st.search_query = "synthwave".into();
        let tr = Track {
            id: "t1".into(),
            title: "Resonance".into(),
            artist: "HOME".into(),
            album: "Odyssey".into(),
            duration: "03:32".into(),
            duration_seconds: 212,
            ..Default::default()
        };
        st.search_songs = vec![tr.clone()];
        st.home_recs = vec![Track {
            id: "t2".into(),
            title: "Tech Noir".into(),
            artist: "Gunship".into(),
            album: "Gunship".into(),
            duration: "04:57".into(),
            duration_seconds: 297,
            ..Default::default()
        }];
        st.current_track = Some(tr);
        st.is_playing = true;
        st.pos = 102.0;
        st.duration = 212.0;

        let backend = TestBackend::new(150, 42);
        let mut term = Terminal::new(backend).unwrap();
        let tm = ThemeManager::new("beatline");
        term.draw(|f| draw_ui(f, &mut st, &tm.current_theme)).unwrap();

        let buf = term.backend().buffer();
        let text: String = buf
            .content()
            .chunks(150)
            .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("AME v3.0.0"));
        assert!(text.contains("Search & Discover"));
        assert!(text.contains("Your Library"));
        assert!(text.contains("SEARCH RESULTS: Tracks"));
        assert!(text.contains("EXPLORE RECOMMENDATIONS"));
        assert!(text.contains("Now Playing"));
        assert!(text.contains("VU Meters"));
        assert!(text.contains("Live Spectrum Visualizer"));
        assert!(text.contains("STREAMING"));
        assert!(text.contains("[F1] Home"));
    }

    #[test]
    fn test_equalizer_and_models_and_themes() {
        assert_eq!(format_seconds(185.0), "03:05");
        assert_eq!(parse_duration_str("04:20"), ("04:20".into(), 260));
        assert_eq!(LoopMode::Off.next(), LoopMode::LoopOne);
        assert_eq!(next_eq_preset_id("flat"), "acoustic");
        let preset = get_eq_preset("bass_boost");
        assert!(compute_preamp_db(&preset.gains_db) < 0.0);
        let mut eq = EqFilterChain::new(48_000.0, "bass_boost");
        assert!(eq.enabled);
        let (l, r) = eq.process_stereo(0.25, -0.25);
        assert!(l.is_finite() && r.is_finite());

        // Verify libopus FFI decoder initializes and handles Opus packet cleanly
        let mut odec = OpusSafeDecoder::new(48_000, 2).expect("libopus init");
        assert_eq!(odec.channels, 2);
        let mut pcm_out = Vec::new();
        // Minimal valid 1-byte Opus TOC silence frame (0xFC = CELT 20ms stereo silence DTX/comfort)
        let res = odec.decode_packet(&[0xFC, 0xFF, 0xFE], &mut pcm_out);
        assert!(res.is_ok());
        assert!(!pcm_out.is_empty());

        // Verify in-process realfft 32-band spectrum peaks near 440Hz vs DC
        let mut analyzer = SpectrumAnalyzer::new(48_000);
        let tone: Vec<f32> = (0..FFT_SIZE)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48_000.0).sin() * 0.5)
            .collect();
        let bands = analyzer.compute_bands(&tone);
        assert_eq!(bands.len(), SPECTRUM_BANDS);
        let peak_band = bands
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
            .map(|(i, _)| i)
            .unwrap();
        assert!(bands[peak_band] > 0.35);

        assert_eq!(beatline_theme().name, "Beatline");
        assert_eq!(oxide_theme().name, "Oxide 26");
        assert_eq!(walzer_theme().name, "Walzer");
    }

    #[test]
    fn test_overhauled_views_and_modals_render_cleanly() {
        let mut st = UiAppState::new(AppSettings::default());
        let tr = Track {
            id: "tr-01".into(),
            title: "Copper Signal".into(),
            artist: "Klangwerk".into(),
            album: "Oxide MK-IV".into(),
            duration: "03:20".into(),
            duration_seconds: 200,
            ..Default::default()
        };
        st.home_recs = vec![tr.clone()];
        st.favourites = vec![tr.clone()];
        st.current_track = Some(tr.clone());
        st.is_playing = true;
        st.duration = 200.0;
        st.stats_summary = StatsSummary {
            period: "month".into(),
            total_seconds: 5400.0,
            total_plays: 42,
            unique_tracks: 12,
            unique_artists: 6,
            top_tracks: vec![TrackStat {
                track: tr,
                play_count: 14,
                listen_seconds: 2800.0,
            }],
            top_artists: vec![ArtistStat {
                name: "Klangwerk".into(),
                play_count: 20,
                listen_seconds: 3600.0,
            }],
            hourly_seconds: [120.0; 24],
        };

        let tm = ThemeManager::new("beatline");
        let render_view = |st: &mut UiAppState| -> String {
            let backend = TestBackend::new(140, 38);
            let mut term = Terminal::new(backend).unwrap();
            term.draw(|f| draw_ui(f, st, &tm.current_theme)).unwrap();
            term.backend()
                .buffer()
                .content()
                .chunks(140)
                .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n")
        };

        st.active_view = ViewId::Home;
        let home_txt = render_view(&mut st);
        assert!(home_txt.contains("Copper Signal"));
        assert!(home_txt.contains("♥"));

        st.active_view = ViewId::Equalizer;
        let eq_txt = render_view(&mut st);
        assert!(eq_txt.contains("ACTIVE PRESET"));
        assert!(eq_txt.contains("60Hz"));

        st.active_view = ViewId::Stats;
        let stats_txt = render_view(&mut st);
        assert!(stats_txt.contains("TOP ARTISTS"));
        assert!(stats_txt.contains("MONTH"));

        st.active_view = ViewId::Settings;
        let cfg_txt = render_view(&mut st);
        assert!(cfg_txt.contains("SYSTEM & DSP CONTROLS"));

        st.song_info = Some(SongInfo {
            album: "Oxide MK-IV".into(),
            release_date: "2026".into(),
            views: "1.2M".into(),
            likes: "48K".into(),
            comments: "920".into(),
            codec_info: "opus 48kHz stereo".into(),
            credits: vec![SongCredit {
                role: "Producer".into(),
                text: "Klangwerk Studio".into(),
            }],
            failed: false,
        });
        st.modal = ModalMode::SongInfo;
        let info_txt = render_view(&mut st);
        assert!(info_txt.contains("SONG INFO & STUDIO CREDITS"));
        assert!(info_txt.contains("1.2M plays"));
        assert!(info_txt.contains("Klangwerk Studio"));

        st.modal = ModalMode::Help;
        let help_txt = render_view(&mut st);
        assert!(help_txt.contains("KEYBINDINGS"));
    }

    #[test]
    fn test_lyrics_parsers_and_sync() {
        let lrc = parse_lrc("[00:05.50]First line\n[00:12.00]Second line");
        assert_eq!(lrc.len(), 2);
        assert_eq!(active_lyric_index(&lrc, 6.0, 0), Some(0));

        let enh = parse_enhanced_lrc("[00:10.00]<00:10.00>Hello <00:10.50>world");
        assert_eq!(enh.len(), 1);
        assert_eq!(enh[0].words.len(), 2);
        assert_eq!(active_word_index(&enh[0], 10.6, 0), Some(1));

        let ttml = r#"<tt><body><div><p begin="1.0s"><span begin="1.0s" end="1.4s">Hi</span><span begin="1.5s" end="2.0s">there</span></p></div></body></tt>"#;
        let parsed_ttml = parse_ttml(ttml);
        assert_eq!(parsed_ttml.len(), 1);
        assert_eq!(parsed_ttml[0].words.len(), 2);
    }
}
