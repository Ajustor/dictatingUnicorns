//! The threads behind the window. The dictation service runs on a worker
//! thread fed by the hotkeys; Whisper runs on a thread of its own, so a
//! press during a transcription gets its « busy » beep at once.

use std::cell::Cell;
use std::thread;
use std::time::Duration;

use application::dictation_service::{DictationService, Ports, Request, ServiceEvent};
use application::errors::SttError;
use application::ports::{HotkeyEvent, ModelStore, SttOptions};
use application::use_cases::prepare_model::PrepareModel;
use application::use_cases::stop_dictation::Speech;
use application::use_cases::switch_mode::Announcements;
use application::use_cases::transcribe::{Heard, TranscribeSpeech};
use crossbeam_channel::{select, Receiver, Sender};
use domain::settings::Settings;
use infrastructure::audio::cpal_recorder::{CpalRecorder, Meter};
use infrastructure::models::http_model_store::HttpModelStore;
use infrastructure::output::clipboard_selection::ClipboardSelection;
use infrastructure::output::enigo_keyboard::EnigoKeyboard;
use infrastructure::placeholders::{NoCues, NoKeyboard, NoSelection, NoVoice};
use infrastructure::stt::cpu;
use infrastructure::stt::whisper_stt::WhisperStt;
use infrastructure::tts::system_tts::SystemTts;
use infrastructure::vad::energy::EnergyDetector;
use infrastructure::vad::silero::SileroVad;
use presentation::status::ModelStatus;

/// What the window hears from the threads, and how it asks them.
pub struct Channels {
    pub service: Receiver<ServiceEvent>,
    pub model: Receiver<ModelStatus>,
    pub requests: Sender<Request>,
    /// The microphone's level, for the dictation bubble.
    pub meter: Meter,
}

/// Starts the Whisper thread and the worker thread; `repaint` wakes the
/// window when something changed.
pub fn start(
    settings: Settings,
    hotkeys: Receiver<HotkeyEvent>,
    repaint: impl Fn() + Send + Clone + 'static,
) -> std::io::Result<Channels> {
    let (model_tx, model) = crossbeam_channel::unbounded();
    let (speech_tx, speech_rx) = crossbeam_channel::unbounded::<Speech>();
    let (heard_tx, heard_rx) = crossbeam_channel::unbounded();
    let (service_tx, service) = crossbeam_channel::unbounded();
    let (requests, requests_rx) = crossbeam_channel::unbounded();
    let recorder = CpalRecorder::new();
    let meter = recorder.meter();

    let wake = repaint.clone();
    let model_id = settings.model;
    thread::Builder::new()
        .name("whisper".into())
        .spawn(move || {
            let notify = |status: ModelStatus| {
                let _ = model_tx.send(status);
                wake();
            };
            let engine = prepare_engine(model_id, &notify);
            // What the last speech said, for the one continuing it.
            let mut previous: Option<String> = None;
            for speech in speech_rx {
                let options = SttOptions {
                    previous: if speech.follows {
                        previous.take()
                    } else {
                        None
                    },
                    ..SttOptions::default()
                };
                let heard = match &engine {
                    Some(engine) => TranscribeSpeech { engine }.execute(&speech, &options),
                    None => Err(SttError::ModelNotLoaded),
                };
                previous = match &heard {
                    Ok(Heard::Speech(transcript)) => Some(transcript.text.clone()),
                    _ => None,
                };
                if heard_tx.send(heard).is_err() {
                    break;
                }
            }
        })?;

    thread::Builder::new()
        .name("dictation".into())
        .spawn(move || {
            let mut service =
                DictationService::new(ports(recorder), settings, announcements(), service_tx);
            let inputs = Inputs {
                hotkeys,
                requests: requests_rx,
                heard: heard_rx,
            };
            run(&mut service, &inputs, &speech_tx, &repaint);
        })?;

    Ok(Channels {
        service,
        model,
        requests,
        meter,
    })
}

/// Downloads the model if needed, then loads it; `None` if either failed.
fn prepare_engine(
    model: domain::settings::ModelId,
    notify: &dyn Fn(ModelStatus),
) -> Option<WhisperStt> {
    // Refused before the download: whisper.cpp would crash the whole app.
    if let Some(why) = cpu::unsupported() {
        log::error!("{why}");
        notify(ModelStatus::Failed(why));
        return None;
    }
    let Some(store) = HttpModelStore::in_data_dir() else {
        notify(ModelStatus::Failed("dossier de données introuvable".into()));
        return None;
    };
    // Whole percents only: the window has no use for more.
    let shown = Cell::new(-1_i32);
    let progress = |p: f32| {
        let percent = (p * 100.0) as i32;
        if percent != shown.replace(percent) {
            notify(ModelStatus::Downloading(p));
        }
    };
    let store: &dyn ModelStore = &store;
    let path = match (PrepareModel { store }).execute(model, &progress) {
        Ok(path) => path,
        Err(e) => {
            notify(ModelStatus::Failed(e.to_string()));
            return None;
        }
    };
    notify(ModelStatus::Loading);
    match WhisperStt::load(&path) {
        Ok(engine) => {
            log::info!("modèle chargé : {}", path.display());
            notify(ModelStatus::Ready);
            Some(engine)
        }
        Err(e) => {
            notify(ModelStatus::Failed(e.to_string()));
            None
        }
    }
}

/// The concrete adapters. Speech synthesis, selection and sounds come with
/// milestone 6.
fn ports(recorder: CpalRecorder) -> Ports {
    let keyboard: Box<dyn application::ports::KeyboardOutput> = match EnigoKeyboard::new() {
        Ok(keyboard) => Box::new(keyboard),
        Err(e) => {
            log::error!("frappe simulée indisponible : {e}");
            Box::new(NoKeyboard {
                reason: e.to_string(),
            })
        }
    };
    let detector: Box<dyn application::ports::VoiceDetector> = match SileroVad::new() {
        Ok(silero) => Box::new(silero),
        Err(e) => {
            log::error!("Silero indisponible, détection par le volume : {e}");
            Box::new(EnergyDetector::default())
        }
    };
    let voice: Box<dyn application::ports::SpeechSynthesizer> = match SystemTts::new() {
        Ok(tts) => Box::new(tts),
        Err(e) => {
            log::error!("lecture à voix haute indisponible : {e}");
            Box::new(NoVoice)
        }
    };
    let selection: Box<dyn application::ports::SelectionReader> = match ClipboardSelection::new() {
        Ok(selection) => Box::new(selection),
        Err(e) => {
            log::error!("lecture de la sélection indisponible : {e}");
            Box::new(NoSelection)
        }
    };
    Ports {
        recorder: Box::new(recorder),
        detector,
        keyboard,
        voice,
        selection,
        cues: Box::new(NoCues),
    }
}

fn announcements() -> Announcements {
    Announcements {
        text_mode: "Mode texte".into(),
        spreadsheet_mode: "Mode tableur".into(),
    }
}

/// How often the worker drains the microphone while listening.
const TICK: Duration = Duration::from_millis(100);

/// What the worker listens to.
struct Inputs {
    hotkeys: Receiver<HotkeyEvent>,
    requests: Receiver<Request>,
    heard: Receiver<Result<Heard, SttError>>,
}

/// The worker's loop: hotkeys and window requests in, speech out to
/// Whisper, transcripts back, and every 100 ms the sentences ended by a
/// pause.
fn run(
    service: &mut DictationService,
    inputs: &Inputs,
    speech: &Sender<Speech>,
    repaint: &dyn Fn(),
) {
    let ticks = crossbeam_channel::tick(TICK);
    loop {
        let mut changed = true;
        select! {
            recv(inputs.hotkeys) -> event => {
                let Ok(event) = event else { break };
                service.hotkey(event);
            }
            recv(inputs.requests) -> request => {
                let Ok(request) = request else { break };
                service.request(request);
            }
            recv(inputs.heard) -> result => {
                let Ok(result) = result else { break };
                service.transcribed(result);
            }
            recv(ticks) -> _ => {
                service.tick();
                changed = false;
            }
        }
        while let Some(captured) = service.take_speech() {
            changed = true;
            if speech.send(captured).is_err() {
                log::info!("fin du thread de dictée");
                return;
            }
        }
        if changed {
            repaint();
        }
    }
    log::info!("fin du thread de dictée");
}
