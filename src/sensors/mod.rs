//! Sensor module for BLE and ANT+ device communication.

pub mod ant;
pub mod cache;
pub mod calibration;
pub mod conflict;
pub mod connection_queue;
pub mod connection_state;
pub mod dual_protocol;
pub mod dynamics;
pub mod ftms;
pub mod fusion;
pub mod health;
pub mod imu;
pub mod incline;
pub mod manager;
pub mod persistence;
pub mod power_meter;
pub mod quality;
pub mod reconnection;
pub mod smo2;
pub mod troubleshooting;
pub mod types;

pub use cache::{CacheError, CachedSensor, SensorCache};
pub use calibration::{
    get_calibration_path, is_calibratable_sensor, CalibrationCommand, CalibrationData,
    CalibrationError, CalibrationInstructions, CalibrationManager, CalibrationProcess,
    CalibrationRecord, CalibrationReminder, CalibrationReminderConfig, CalibrationReminderType,
    CalibrationRequest, CalibrationRequestTracker, CalibrationResponse, CalibrationResult,
    CalibrationStep, CalibrationType, DEFAULT_CALIBRATION_REMINDER_DAYS,
    MAX_CALIBRATION_REMINDER_DAYS, MIN_CALIBRATION_REMINDER_DAYS,
};
pub use conflict::{
    get_conflict_preference_path, ConflictDetector, ConflictDetectorConfig, ConflictError,
    ConflictInfo, ConflictPreference, ConflictPreferenceManager, ConflictSummary, DataSource,
    DataType, FailoverResult, ResolutionStrategy, SensorConflict,
};
pub use connection_queue::{ConnectionQueue, ConnectionQueueEntry, SensorPriority};
pub use connection_state::{
    ConnectionLifecycleState, ConnectionStateMachine, ConnectionStateMachineConfig,
    ConnectionStateManager, ConnectionStateStats, InvalidTransitionError, StateTransition,
};
pub use dual_protocol::{
    get_preference_path, DetectionResult, DualProtocolBinding, DualProtocolDetector,
    MatchConfidence, PreferenceError, ProtocolPreference, ProtocolPreferenceData,
    ProtocolPreferenceManager, SensorIdentifier, SensorManufacturer,
};
pub use dynamics::{
    CyclingDynamicsData, CyclingDynamicsProvider, DefaultDynamicsProvider, DynamicsAverages,
    LeftRightBalance, PedalSmoothness, PowerFeatures, PowerMeasurementData, PowerMeasurementParser,
    PowerPhase, TorqueEffectiveness,
};
pub use fusion::{CadenceFusion, FusionDiagnostics, FusionMode, SensorFusion, SensorFusionConfig};
pub use health::{
    ConnectionHealth, ConnectionHealthConfig, ConnectionHealthMonitor, HealthStats, HealthStatus,
};
pub use imu::{
    DefaultMotionProvider, ImuCalibration, ImuError, MotionProvider, MotionSample,
    MotionSensorInfo, MotionSensorState, Quaternion, Vector3,
};
pub use incline::{
    DefaultInclineController, GradientSmoother, GradientState, InclineConfig, InclineController,
    IntensityScaler,
};
pub use manager::SensorManager;
pub use persistence::{
    ConnectionSession, ConnectionSessionManager, PersistenceError, SessionSensor,
};
pub use power_meter::{
    is_power_protocol, provides_power_data, ExpectedPowerMeter, ExtendedDiscoveryDecision,
    ExtendedPowerMeterDiscoveryConfig, PowerMeterWakeUpConfig, PowerMeterWakeUpDetector,
    WakeUpDetectionResult, WakeUpHint, WakeUpHintType, DEFAULT_EXTENDED_DISCOVERY_SECS,
    DEFAULT_STANDARD_DISCOVERY_SECS, EXTENDED_DISCOVERY_THRESHOLD_SECS,
};
pub use quality::{
    ConnectionQuality, ConnectionQualityConfig, ConnectionQualityMonitor, QualityLevel,
    QualityMetrics, QualityStats,
};
pub use reconnection::{
    ExponentialBackoff, ExponentialBackoffConfig, ReconnectionManager, ReconnectionStats,
};
pub use smo2::{
    DefaultSmO2Provider, MuscleLocation, SmO2Error, SmO2Provider, SmO2Reading, SmO2Sensor,
    SmO2Status,
};
pub use troubleshooting::{
    get_ant_plus_tips, get_calibration_tips, get_connection_drop_tips, get_no_sensors_tips,
    get_poor_signal_tips, get_power_meter_tips, get_protocol_specific_tips, ContextualTip,
    DetectedIssue, IssueDetector, TipPriority, TroubleshootingCategory, TroubleshootingGuide,
    TroubleshootingTip,
};
pub use types::{
    ConnectionState, DiscoveredSensor, DiscoveryPhase, DiscoveryProgress, ParallelDiscoveryResult,
    ProgressiveTimeoutConfig, ProgressiveTimeoutState, Protocol, SensorConfig, SensorError,
    SensorEvent, SensorReading, SensorState, SensorType, StopReason, TimeoutDecision,
};
