//! Voice control module with Vosk speech recognition.
//!
//! This module provides offline voice control functionality using Vosk speech
//! recognition for hands-free workout control.
//!
//! ## Features
//!
//! - **Model Management**: Automatic download and installation of Vosk models
//! - **Speech Recognition**: Local speech-to-text using Vosk
//! - **Command Parsing**: Convert recognized speech to workout commands
//! - **Audio Capture**: Cross-platform microphone input using cpal
//!
//! ## Architecture
//!
//! ```text
//! ┌─────────────────────────────────────────────────────────────┐
//! │                    VoiceEngine                               │
//! │  Orchestrates audio capture -> recognition -> commands      │
//! ├─────────────────────────────────────────────────────────────┤
//! │  AudioInputCapture  |  Recognizer  |  CommandParser         │
//! │  (cpal microphone)  |  (Vosk)      |  (phrase->command)     │
//! ├─────────────────────────────────────────────────────────────┤
//! │                    VoskModelManager                          │
//! │  Model download, extraction, and lifecycle management       │
//! └─────────────────────────────────────────────────────────────┘
//! ```
//!
//! ## Usage
//!
//! ```rust,ignore
//! use rustride::voice::{VoskModelManager, ModelState};
//!
//! // Check if model is available
//! let manager = VoskModelManager::new();
//! match manager.state() {
//!     ModelState::Ready => {
//!         // Model is ready for use
//!     }
//!     ModelState::NotInstalled => {
//!         // Need to download model
//!         manager.download_model().await?;
//!     }
//!     _ => {}
//! }
//! ```
//!
//! ## Module Organization
//!
//! - [`model_manager`] - Vosk model download, installation, and state management
//!
//! ## Configuration
//!
//! Voice control settings are stored in `AccessibilitySettings` in `storage/config.rs`:
//! - `voice_control_enabled` - Master enable/disable
//! - `voice_activation` - Activation mode (AlwaysOn, PushToTalk, Off)
//!
//! ## Model Storage
//!
//! The Vosk model is stored in the application data directory:
//! - Windows: `%APPDATA%\RustRide\vosk-model`
//! - macOS: `~/Library/Application Support/RustRide/vosk-model`
//! - Linux: `~/.local/share/RustRide/vosk-model`

pub mod audio_input;
pub mod command_parser;
pub mod download;
pub mod engine;
pub mod error;
pub mod executor;
pub mod feedback;
pub mod model_manager;
pub mod push_to_talk;
pub mod recognizer;
pub mod wake_word;

// Re-export main types
pub use audio_input::{
    AudioInputCapture, AudioInputConfig, AudioInputDeviceInfo, AudioInputError, AudioRingBuffer,
    CaptureState, DEFAULT_BUFFER_SIZE, VOSK_CHANNELS, VOSK_SAMPLE_RATE,
};
pub use download::{format_bytes, DownloadError, DownloadProgress, ModelDownloader};
pub use engine::{
    ActivationMode, CommandCooldown, VoiceEngine, VoiceEngineConfig, VoiceEngineError,
    VoiceEngineEvent, VoiceEngineState,
};
pub use model_manager::{
    LifecycleEventCallback, ModelLifecycleEvent, ModelLifecycleStateMachine, ModelState,
    PartialDownloadInfo, VoskModelError, VoskModelManager,
};
pub use recognizer::{
    RecognitionResult, RecognizerConfig, RecognizerError, ThreadSafeRecognizer,
    DEFAULT_RECOGNITION_TIMEOUT_MS, RECOGNIZER_SAMPLE_RATE,
};
// Re-export VoiceActivation from config for convenience
pub use crate::storage::config::VoiceActivation;
pub use command_parser::{
    levenshtein_distance, string_similarity, CommandParser, ParseResult, DEFAULT_MIN_CONFIDENCE,
};
pub use error::{RetryConfig, RetryState, VoiceControlError, VoiceErrorCategory};
pub use executor::{ExecutorContext, MappingResult, VoiceCommandExecutor, VoiceExecutorError};
pub use feedback::{VoiceFeedback, VoiceFeedbackConfig, VoiceFeedbackError, VoiceFeedbackEvent};
pub use push_to_talk::{
    PushToTalkConfig, PushToTalkEvent, PushToTalkHandler, PushToTalkKey, PushToTalkState,
    DEFAULT_MAX_HOLD_DURATION_MS, DEFAULT_MIN_HOLD_DURATION_MS, DEFAULT_PUSH_TO_TALK_KEY,
};
pub use wake_word::{
    wake_word_grammar, WakeWordConfig, WakeWordDetector, WakeWordEvent, WakeWordState,
    DEFAULT_ACTIVE_LISTENING_DURATION_MS, WAKE_PHRASES,
};
