//! The microphone with cpal. A cpal stream cannot move between threads, so
//! it lives on an audio thread of its own, driven through a channel.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use application::audio::AudioClip;
use application::errors::AudioError;
use application::ports::{AudioRecorder, MicrophoneList};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

use super::convert::{to_mono, StreamResampler};

enum Command {
    /// With the microphone's name, `None` for the default one.
    Start(
        Option<String>,
        crossbeam_channel::Sender<Result<(), AudioError>>,
    ),
    Drain(crossbeam_channel::Sender<Result<AudioClip, AudioError>>),
    Stop(crossbeam_channel::Sender<Result<AudioClip, AudioError>>),
}

pub struct CpalRecorder {
    commands: crossbeam_channel::Sender<Command>,
    /// The last loudness, as f32 bits, for the meter.
    level: Arc<AtomicU32>,
    microphone: Option<String>,
}

impl CpalRecorder {
    /// Starts the audio thread; the microphone opens only while recording.
    pub fn new() -> Self {
        let (commands, received) = crossbeam_channel::unbounded();
        let level = Arc::new(AtomicU32::new(0));
        let meter = Arc::clone(&level);
        thread::Builder::new()
            .name("audio".into())
            .spawn(move || audio_thread(&received, &meter))
            .map_or_else(
                |e| log::error!("le thread audio n'a pas démarré : {e}"),
                |_| (),
            );
        Self {
            commands,
            level,
            microphone: None,
        }
    }

    fn ask<T>(
        &self,
        command: impl FnOnce(crossbeam_channel::Sender<Result<T, AudioError>>) -> Command,
    ) -> Result<T, AudioError> {
        let (reply, answer) = crossbeam_channel::bounded(1);
        self.commands
            .send(command(reply))
            .map_err(|_| AudioError::Device("thread audio arrêté".into()))?;
        answer
            .recv()
            .map_err(|_| AudioError::Device("thread audio arrêté".into()))?
    }
}

/// The microphone's level, readable from any thread: the listening
/// indicator's meter.
#[derive(Clone)]
pub struct Meter(Arc<AtomicU32>);

impl Meter {
    /// The current level, 0 to 1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
}

impl CpalRecorder {
    /// A handle on the level, kept by the window.
    pub fn meter(&self) -> Meter {
        Meter(Arc::clone(&self.level))
    }
}

impl Default for CpalRecorder {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioRecorder for CpalRecorder {
    fn use_microphone(&mut self, name: Option<&str>) {
        self.microphone = name.map(str::to_string);
    }

    fn start(&mut self) -> Result<(), AudioError> {
        let microphone = self.microphone.clone();
        self.ask(|reply| Command::Start(microphone, reply))
    }

    fn drain(&mut self) -> Result<AudioClip, AudioError> {
        self.ask(Command::Drain)
    }

    fn stop(&mut self) -> Result<AudioClip, AudioError> {
        self.ask(Command::Stop)
    }

    fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }
}

/// A recording under way.
struct Recording {
    _stream: cpal::Stream,
    samples: Arc<Mutex<Vec<f32>>>,
    /// From the microphone's rate to 16 kHz, across drains.
    resampler: StreamResampler,
}

impl Recording {
    /// What the microphone gave since the last call, at 16 kHz.
    fn take(&mut self) -> Vec<f32> {
        let samples =
            std::mem::take(&mut *self.samples.lock().unwrap_or_else(PoisonError::into_inner));
        self.resampler.push(&samples)
    }
}

fn audio_thread(commands: &crossbeam_channel::Receiver<Command>, level: &Arc<AtomicU32>) {
    let mut recording: Option<Recording> = None;
    for command in commands {
        match command {
            Command::Start(microphone, reply) => {
                let started = open(level, microphone.as_deref()).map(|r| recording = Some(r));
                let _ = reply.send(started);
            }
            Command::Drain(reply) => {
                let clip = match &mut recording {
                    Some(r) => Ok(AudioClip::new(r.take())),
                    None => Err(AudioError::NotRecording),
                };
                let _ = reply.send(clip);
            }
            Command::Stop(reply) => {
                let clip = match recording.take() {
                    Some(mut r) => {
                        let mut samples = r.take();
                        samples.extend(r.resampler.finish());
                        drop(r);
                        level.store(0, Ordering::Relaxed);
                        Ok(AudioClip::new(samples))
                    }
                    None => Err(AudioError::NotRecording),
                };
                let _ = reply.send(clip);
            }
        }
    }
}

/// Opens the microphone and starts filling a buffer, in mono.
fn open(level: &Arc<AtomicU32>, microphone: Option<&str>) -> Result<Recording, AudioError> {
    let device = input_device(microphone).ok_or(AudioError::NoMicrophone)?;
    let config = device
        .default_input_config()
        .map_err(|e| AudioError::Device(e.to_string()))?;
    let samples: Arc<Mutex<Vec<f32>>> = Arc::default();
    let channels = usize::from(config.channels());
    let rate = config.sample_rate();
    let stream = match config.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, &config, channels, &samples, level),
        SampleFormat::I16 => build::<i16>(&device, &config, channels, &samples, level),
        SampleFormat::U16 => build::<u16>(&device, &config, channels, &samples, level),
        SampleFormat::I32 => build::<i32>(&device, &config, channels, &samples, level),
        other => Err(AudioError::Device(format!(
            "format {other} non pris en charge"
        ))),
    }?;
    stream
        .play()
        .map_err(|e| AudioError::Device(e.to_string()))?;
    Ok(Recording {
        _stream: stream,
        samples,
        resampler: StreamResampler::new(rate),
    })
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    channels: usize,
    samples: &Arc<Mutex<Vec<f32>>>,
    level: &Arc<AtomicU32>,
) -> Result<cpal::Stream, AudioError>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let buffer = Arc::clone(samples);
    let meter = Arc::clone(level);
    device
        .build_input_stream(
            config.config(),
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let floats: Vec<f32> = data.iter().map(|s| s.to_sample::<f32>()).collect();
                let mono = to_mono(&floats, channels);
                let rms =
                    (mono.iter().map(|s| s * s).sum::<f32>() / mono.len().max(1) as f32).sqrt();
                meter.store(rms.to_bits(), Ordering::Relaxed);
                buffer
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .extend(mono);
            },
            |e| log::error!("micro : {e}"),
            None,
        )
        .map_err(|e| AudioError::Device(e.to_string()))
}

/// Which of the microphones `names` to open: the one called `wanted`, or the
/// system's default one (`None`) when nothing is wanted or it is unplugged.
fn pick(names: &[String], wanted: Option<&str>) -> Option<usize> {
    let wanted = wanted?;
    names.iter().position(|name| name == wanted)
}

/// The name of `device`, as the system shows it.
fn name_of(device: &cpal::Device) -> Option<String> {
    device.description().ok().map(|d| d.name().to_string())
}

/// The microphones plugged in, with cpal.
pub struct CpalMicrophones;

impl MicrophoneList for CpalMicrophones {
    fn names(&self) -> Result<Vec<String>, AudioError> {
        let devices = cpal::default_host()
            .input_devices()
            .map_err(|e| AudioError::Device(e.to_string()))?;
        Ok(devices.filter_map(|d| name_of(&d)).collect())
    }
}

/// The microphone called `wanted`, or the system's default one.
fn input_device(wanted: Option<&str>) -> Option<cpal::Device> {
    let host = cpal::default_host();
    if wanted.is_some() {
        let devices: Vec<cpal::Device> = host
            .input_devices()
            .map(Iterator::collect)
            .unwrap_or_default();
        let names: Vec<String> = devices
            .iter()
            .map(|d| name_of(d).unwrap_or_default())
            .collect();
        match pick(&names, wanted) {
            Some(i) => return devices.into_iter().nth(i),
            None => log::warn!(
                "micro « {} » introuvable : micro par défaut",
                wanted.unwrap_or_default()
            ),
        }
    }
    host.default_input_device()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn plugged() -> Vec<String> {
        vec!["Micro intégré".into(), "Casque USB".into()]
    }

    #[rstest]
    #[case(Some("Casque USB"), Some(1))]
    #[case(Some("Micro intégré"), Some(0))]
    #[case(None, None)]
    #[case(Some("Casque débranché"), None)]
    fn the_wanted_microphone_is_found_by_name(
        #[case] wanted: Option<&str>,
        #[case] expected: Option<usize>,
    ) {
        assert_eq!(pick(&plugged(), wanted), expected);
    }

    /// Needs a sound card: `cargo test -p infrastructure -- --ignored`.
    #[test]
    #[ignore = "needs the machine's microphones"]
    fn the_plugged_microphones_have_names() {
        let names = CpalMicrophones.names().expect("listed");
        println!("{names:#?}");
        assert!(names.iter().all(|name| !name.is_empty()));
    }

    /// Opens each microphone by its name and records half a second: rates
    /// and channel counts differ from one to another (a Bluetooth headset).
    #[test]
    #[ignore = "needs the machine's microphones"]
    fn each_microphone_records_when_chosen_by_name() {
        for name in CpalMicrophones.names().expect("listed") {
            let mut recorder = CpalRecorder::new();
            recorder.use_microphone(Some(&name));
            recorder.start().expect("started");
            thread::sleep(std::time::Duration::from_millis(500));
            let clip = recorder.stop().expect("stopped");
            println!("{name}: {:?}", clip.duration());
            assert!(
                clip.duration() > std::time::Duration::from_millis(250),
                "{name} gave too little"
            );
        }
    }
}
