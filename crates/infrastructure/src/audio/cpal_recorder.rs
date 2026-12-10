//! The microphone with cpal. A cpal stream cannot move between threads, so
//! it lives on an audio thread of its own, driven through a channel.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use application::audio::AudioClip;
use application::errors::AudioError;
use application::ports::AudioRecorder;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

use super::convert::{to_mono, to_whisper_rate};

enum Command {
    Start(crossbeam_channel::Sender<Result<(), AudioError>>),
    Stop(crossbeam_channel::Sender<Result<AudioClip, AudioError>>),
}

pub struct CpalRecorder {
    commands: crossbeam_channel::Sender<Command>,
    /// The last loudness, as f32 bits, for the meter.
    level: Arc<AtomicU32>,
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
        Self { commands, level }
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

impl Default for CpalRecorder {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioRecorder for CpalRecorder {
    fn start(&mut self) -> Result<(), AudioError> {
        self.ask(Command::Start)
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
    rate: u32,
}

fn audio_thread(commands: &crossbeam_channel::Receiver<Command>, level: &Arc<AtomicU32>) {
    let mut recording: Option<Recording> = None;
    for command in commands {
        match command {
            Command::Start(reply) => {
                let started = open(level).map(|r| recording = Some(r));
                let _ = reply.send(started);
            }
            Command::Stop(reply) => {
                let clip = match recording.take() {
                    Some(r) => {
                        let rate = r.rate;
                        let samples = std::mem::take(
                            &mut *r.samples.lock().unwrap_or_else(PoisonError::into_inner),
                        );
                        drop(r);
                        level.store(0, Ordering::Relaxed);
                        Ok(AudioClip::new(to_whisper_rate(&samples, rate)))
                    }
                    None => Err(AudioError::NotRecording),
                };
                let _ = reply.send(clip);
            }
        }
    }
}

/// Opens the default microphone and starts filling a buffer, in mono.
fn open(level: &Arc<AtomicU32>) -> Result<Recording, AudioError> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or(AudioError::NoMicrophone)?;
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
        rate,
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
