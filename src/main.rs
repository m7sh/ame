mod artwork;
mod audio_cache;
mod audio_engine;
mod equalizer;
mod gui;
mod integrations;
mod models;
mod mpris;
mod player;
mod storage;
mod stream_resolver;
mod theme;
mod ytmusic;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(first) = args.first() {
        match first.as_str() {
            "--help" | "-h" => {
                println!(
                    "ame {} — pure-Rust desktop YouTube Music player\n\n\
                     Usage:\n  ame                  Launch desktop app\n  ame --version        Show version\n  ame --help, -h       Show help",
                    env!("CARGO_PKG_VERSION")
                );
                return Ok(());
            }
            "--version" | "-V" => {
                println!("ame {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--update" | "update" => {
                let exe_dir = std::env::current_exe().ok().and_then(|p| {
                    p.parent()
                        .and_then(|d| d.parent())
                        .and_then(|d| d.parent())
                        .map(|d| d.to_path_buf())
                });
                if let Some(dir) = exe_dir {
                    let sh = dir.join("update.sh");
                    if sh.exists() {
                        let status = std::process::Command::new("bash")
                            .arg(sh)
                            .args(&args[1..])
                            .status()
                            .expect("failed to execute update.sh");
                        std::process::exit(status.code().unwrap_or(0));
                    }
                }
            }
            "--uninstall" | "uninstall" => {
                let exe_dir = std::env::current_exe().ok().and_then(|p| {
                    p.parent()
                        .and_then(|d| d.parent())
                        .and_then(|d| d.parent())
                        .map(|d| d.to_path_buf())
                });
                if let Some(dir) = exe_dir {
                    let sh = dir.join("uninstall.sh");
                    if sh.exists() {
                        let status = std::process::Command::new("bash")
                            .arg(sh)
                            .args(&args[1..])
                            .status()
                            .expect("failed to execute uninstall.sh");
                        std::process::exit(status.code().unwrap_or(0));
                    }
                }
            }
            _ => {}
        }
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .worker_threads(4)
        .build()
        .expect("Failed to start Tokio runtime");
    let rt_handle = rt.handle().clone();

    let viewport = egui::ViewportBuilder::default()
        .with_title("ame")
        .with_app_id("ame")
        .with_inner_size([1320.0, 820.0])
        .with_min_inner_size([860.0, 560.0]);

    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    let res = eframe::run_native(
        "ame",
        options,
        Box::new(move |cc| Ok(Box::new(gui::AmeApp::new(cc, rt_handle)))),
    );
    drop(rt);
    res
}

#[cfg(test)]
mod tests {
    use crate::audio_cache::AudioCache;
    use crate::audio_engine::{
        EqFilterChain, FFT_SIZE, OpusSafeDecoder, SPECTRUM_BANDS, SpectrumAnalyzer,
    };
    use crate::equalizer::{compute_preamp_db, get_eq_preset, next_eq_preset_id};
    use crate::models::{LoopMode, Track, format_seconds, parse_duration_str};
    use crate::player::RustPlayer;
    use crate::stream_resolver::StreamResolver;
    use crate::theme::{
        beatline_theme, bitchord_dark_theme, bitchord_light_theme, oxide_theme, walzer_theme,
    };

    fn sample_track(id: &str, title: &str) -> Track {
        Track {
            id: id.into(),
            title: title.into(),
            artist: "Test Artist".into(),
            album: "Test Album".into(),
            duration: "03:00".into(),
            duration_seconds: 180,
            ..Default::default()
        }
    }

    #[test]
    fn test_models_loop_modes_and_themes() {
        assert_eq!(format_seconds(185.0), "03:05");
        assert_eq!(parse_duration_str("04:20"), ("04:20".into(), 260));
        assert_eq!(LoopMode::Off.next(), LoopMode::LoopAll);
        assert_eq!(LoopMode::LoopAll.next(), LoopMode::LoopOne);
        assert_eq!(LoopMode::LoopOne.next(), LoopMode::StopAfterOne);
        assert_eq!(LoopMode::StopAfterOne.next(), LoopMode::Off);
        assert_eq!(next_eq_preset_id("flat"), "acoustic");
        assert!(compute_preamp_db(&get_eq_preset("bass_boost").gains_db) < 0.0);
        assert_eq!(bitchord_dark_theme().name, "BitChord Dark");
        assert_eq!(bitchord_light_theme().name, "BitChord Light");
        assert_eq!(beatline_theme().name, "Beatline");
        assert_eq!(oxide_theme().name, "Oxide 26");
        assert_eq!(walzer_theme().name, "Walzer");
    }

    #[test]
    fn test_audio_dsp_opus_and_fft() {
        let mut eq = EqFilterChain::new(48_000.0, "bass_boost");
        assert!(eq.enabled);
        let (l, r) = eq.process_stereo(0.25, -0.25);
        assert!(l.is_finite() && r.is_finite());

        eq.update_gains(48_000.0, &[3.0, 0.0, 0.0, 2.0, 0.0, 0.0, 1.5]);
        assert!(eq.enabled);
        let (l2, r2) = eq.process_stereo(0.1, -0.1);
        assert!(l2.is_finite() && r2.is_finite());

        let mut odec = OpusSafeDecoder::new(48_000, 2).expect("libopus init");
        let mut pcm_out = Vec::new();
        assert!(odec.decode_packet(&[0xFC, 0xFF, 0xFE], &mut pcm_out).is_ok());
        assert!(!pcm_out.is_empty());

        let mut analyzer = SpectrumAnalyzer::new(48_000);
        let tone: Vec<f32> = (0..FFT_SIZE)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48_000.0).sin() * 0.5)
            .collect();
        let bands = analyzer.compute_bands(&tone);
        assert_eq!(bands.len(), SPECTRUM_BANDS);
        assert!(bands.iter().copied().fold(0.0f32, f32::max) > 0.35);
    }

    #[tokio::test]
    async fn test_queue_shuffle_unshuffle_reorder_and_play_next() {
        let http = reqwest::Client::new();
        let cache = AudioCache::new(http.clone());
        let resolver = StreamResolver::new(http.clone(), cache);
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let player = RustPlayer::new(resolver, http, tx);

        let tracks: Vec<Track> = (0..12)
            .map(|i| sample_track(&format!("t{i}"), &format!("Track {i}")))
            .collect();
        let orig_ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
        player.append_many(tracks).await;

        // Play next puts track at index 0
        player.play_next(sample_track("next", "Play Next")).await;
        assert_eq!(player.state.lock().await.queue[0].id, "next");
        player.remove_queue_item(0).await;

        // Move item reorder
        player.move_queue_item(0, 2).await;
        assert_eq!(player.state.lock().await.queue[2].id, "t0");
        player.move_queue_item(2, 0).await;
        assert_eq!(player.state.lock().await.queue[0].id, "t0");

        // Shuffle & unshuffle restores exact original order
        let sh = player.toggle_shuffle().await;
        assert!(sh);
        let un = player.toggle_shuffle().await;
        assert!(!un);
        let restored: Vec<String> = player
            .state
            .lock()
            .await
            .queue
            .iter()
            .map(|t| t.id.clone())
            .collect();
        assert_eq!(restored, orig_ids);

        // Append autoplay while stopped won't crash and respects clear
        player.clear_queue().await;
        assert!(player.state.lock().await.queue.is_empty());
        assert!(!player.state.lock().await.shuffled);

        player.shutdown().await;
    }

    fn write_tiny_wav(path: &std::path::Path, sample_rate: u32, frames: u32) {
        let mut buf = Vec::with_capacity(44 + frames as usize * 4);
        let data_len = frames * 4;
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data_len).to_le_bytes());
        buf.extend_from_slice(b"WAVEfmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
        buf.extend_from_slice(&2u16.to_le_bytes()); // stereo
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&(sample_rate * 4).to_le_bytes());
        buf.extend_from_slice(&4u16.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_len.to_le_bytes());
        for i in 0..frames {
            let s = ((i as f32 * 0.05).sin() * 4000.0) as i16;
            buf.extend_from_slice(&s.to_le_bytes());
            buf.extend_from_slice(&s.to_le_bytes());
        }
        std::fs::write(path, buf).unwrap();
    }

    #[tokio::test]
    async fn test_audio_engine_emits_eof_and_no_seek_deadlock() {
        use crate::audio_engine::{AudioEngine, AudioEvent, AudioSourceSpec};
        let wav = std::path::PathBuf::from("/tmp/ame_eof_test.wav");
        write_tiny_wav(&wav, 48_000, 4_800); // 100 ms stereo PCM

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let engine = AudioEngine::new(tx, reqwest::Client::new(), tokio::runtime::Handle::current());
        let spec = AudioSourceSpec {
            url: wav.to_string_lossy().to_string(),
            cached_path: Some(wav.to_string_lossy().to_string()),
            headers: Vec::new(),
            mime_type: "audio/wav".to_string(),
            duration_hint: 0.1,
            loudness_db: 0.0,
        };
        engine.load_and_play(0, spec, 0.0);
        engine.activate_deck(0);
        engine.seek_to(0.0);
        engine.seek_rel(0.01);

        // Give decoder_worker a moment to decode the entire WAV and hit UnexpectedEof
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        // Drain audio buffer like a real cpal output callback would
        engine.drain_deck_for_test(6_000);

        let mut saw_ended = false;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
        while tokio::time::Instant::now() < deadline {
            if let Ok(Some(ev)) =
                tokio::time::timeout(std::time::Duration::from_millis(150), rx.recv()).await
            {
                if matches!(ev, AudioEvent::Ended { deck_id: 0, .. }) {
                    saw_ended = true;
                    break;
                }
            }
        }
        engine.shutdown();
        let _ = std::fs::remove_file(&wav);
        assert!(saw_ended, "AudioEngine must emit Ended cleanly when a track finishes");
    }
}
