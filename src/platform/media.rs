//! macOS: системное «Сейчас играет» и медиа-клавиши через `souvlaki`
//! (MPNowPlayingInfoCenter + MPRemoteCommandCenter). Без этого F8/F9/F10 и виджет
//! в Пункте управления не знают о приложении.

use crate::platform::MediaEvent;
use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};
use std::sync::Arc;
use std::time::Duration;
use yamusic_core::player::Player;

/// Перевести событие souvlaki в наши команды; None — событие не поддерживаем.
fn map(e: MediaControlEvent) -> Option<MediaEvent> {
    Some(match e {
        MediaControlEvent::Play => MediaEvent::Play,
        MediaControlEvent::Pause => MediaEvent::Pause,
        MediaControlEvent::Toggle => MediaEvent::PlayPause,
        MediaControlEvent::Next => MediaEvent::Next,
        MediaControlEvent::Previous => MediaEvent::Prev,
        MediaControlEvent::SetPosition(p) => MediaEvent::Seek(p.0.as_secs_f32()),
        // Остальное (громкость, повтор, перемешивание, стоп) на macOS не приходит.
        _ => return None,
    })
}

/// Запустить интеграцию. Вызывать с главного потока: MPNowPlayingInfoCenter создаётся там.
pub fn spawn(player: Player, on_event: impl Fn(MediaEvent) + Send + Sync + 'static) {
    let handler = Arc::new(on_event);
    let config = PlatformConfig { display_name: env!("APP_NAME"), dbus_name: "yamusic_rs", hwnd: None };
    let mut controls = match MediaControls::new(config) {
        Ok(c) => c,
        Err(_) => {
            yamusic_core::config::log("медиа-клавиши: macOS не дал создать MediaControls");
            return;
        }
    };
    let h = handler.clone();
    if controls
        .attach(move |e| {
            if let Some(ev) = map(e) {
                h(ev);
            }
        })
        .is_err()
    {
        yamusic_core::config::log("медиа-клавиши: не удалось подписаться на команды");
        return;
    }

    // Публикуем состояние по изменению трека или паузы: раз в полсекунды, как MPRIS.
    std::thread::spawn(move || {
        let mut last: Option<(String, bool)> = None;
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let s = player.state();
            let key = (s.track.as_ref().map(|t| t.id.clone()).unwrap_or_default(), s.playing);
            if last.as_ref() == Some(&key) {
                continue;
            }
            last = Some(key);

            let Some(t) = s.track.as_ref() else {
                let _ = controls.set_playback(MediaPlayback::Stopped);
                let _ = controls.set_metadata(MediaMetadata { title: None, artist: None, album: None, cover_url: None, duration: None });
                continue;
            };
            let duration = if s.duration > 0.0 {
                Some(Duration::from_secs_f32(s.duration))
            } else {
                (t.duration_ms > 0).then(|| Duration::from_millis(t.duration_ms))
            };
            // `Track::cover` — это голый URI без схемы, его нельзя отдать системе.
            // cover_url собирает полноценный https-адрес нужного размера.
            let cover = t.cover_url(400);
            let _ = controls.set_metadata(MediaMetadata {
                title: Some(t.title.as_str()),
                artist: Some(t.artists.as_str()),
                album: Some(t.album_title.as_str()),
                cover_url: cover.as_deref(),
                duration,
            });
            let progress = Some(MediaPosition(Duration::from_secs_f32(s.position.max(0.0))));
            let playback = if s.playing { MediaPlayback::Playing { progress } } else { MediaPlayback::Paused { progress } };
            let _ = controls.set_playback(playback);
        }
    });
}
