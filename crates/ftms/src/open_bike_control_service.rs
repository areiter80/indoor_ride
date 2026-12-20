use async_trait::async_trait;
use btleplug::api::{CharPropFlags, Characteristic, Service, ValueNotification, WriteType};
use btleplug::platform::Peripheral;
use tokio::sync::{broadcast, watch};
use tokio::time;
use uuid::Uuid;

use crate::connectivity::{ConnectionError, SubscriptionError, GATT_TIMEOUT};

use super::gatt::{self, GattService, ServiceKind};
use super::gatt_link::{GattLink, SessionHandler};
use super::link_supervisor::Link;
use super::open_bike_control::{parse_button_state, ButtonChange};
use super::uuids::{OBC_APP_INFO_UUID, OBC_BUTTON_STATE_UUID, OPEN_BIKE_CONTROL_SERVICE_UUID};

static LOGGER_TARGET: &str = "OBC";

/**
 * Button messages buffered for each receiver of `buttons`. A rider presses a few a second
 * at most.
 */
const BUTTON_BUFFER: usize = 32;

/**
 * The OpenBikeControl service of a bike controller (or of BikeControl acting as one):
 * btleplug's `Peripheral` in the app, `FakePeripheral` in tests. Every link gets a session
 * that subscribes to Button State and publishes each message's changes (`buttons`).
 * Reconnecting is the link supervisor's job: the service is a `Link`. Clones share the
 * link. Modelled on `HeartRateService`.
 */
#[derive(Debug, Clone)]
pub struct OpenBikeControlService<P: gatt::GattPeripheral = Peripheral> {
    link: GattLink<P, ButtonPublisher>,
    app_info: Option<Characteristic>,
}

/**
 * The service's `SessionHandler`: subscribes to Button State on every link and publishes
 * what it notifies.
 */
#[derive(Debug)]
struct ButtonPublisher {
    button_state: Characteristic,
    buttons: broadcast::Sender<Vec<ButtonChange>>,
}

impl<P: gatt::GattPeripheral> OpenBikeControlService<P> {
    /**
     * Returns None if the service has no Button State that notifies. App Information is
     * optional.
     */
    pub fn new(peripheral: P, service: Service) -> Option<OpenBikeControlService<P>> {
        let mut button_state = None;
        let mut app_info = None;
        for characteristic in service.characteristics {
            match characteristic.uuid {
                OBC_BUTTON_STATE_UUID => button_state = Some(characteristic),
                OBC_APP_INFO_UUID => app_info = Some(characteristic),
                _ => {}
            }
        }
        let Some(button_state) = button_state else {
            log::info!(target: &LOGGER_TARGET, "OpenBikeControl service has no Button State");
            return None;
        };
        if !button_state.properties.contains(CharPropFlags::NOTIFY) {
            log::info!(target: &LOGGER_TARGET, "Button State doesn't notify");
            return None;
        }
        let publisher = ButtonPublisher {
            button_state,
            buttons: broadcast::channel(BUTTON_BUFFER).0,
        };
        Some(OpenBikeControlService {
            link: GattLink::new(peripheral, publisher, LOGGER_TARGET),
            app_info,
        })
    }

    /**
     * Connects unless connected, and starts the link's session (see `GattLink::connect`).
     */
    pub async fn connect(&self) -> Result<(), ConnectionError> {
        self.link.connect().await
    }

    /**
     * Starts the link's session unless it has one: subscribes to Button State.
     */
    pub async fn ensure_session(&self) -> Result<(), SubscriptionError> {
        self.link.ensure_session().await
    }

    /**
     * The buttons each Button State message of every link changed, from now on, until the
     * service is closed.
     */
    pub fn buttons(&self) -> broadcast::Receiver<Vec<ButtonChange>> {
        self.link.handler().buttons.subscribe()
    }

    /**
     * Writes an App Information message (`open_bike_control::encode_app_info`). The
     * controller forgets it on every disconnect, so write it on every new link. Does
     * nothing if the controller has no App Information characteristic.
     */
    pub async fn send_app_info(&self, message: &[u8]) -> Result<(), ConnectionError> {
        let Some(app_info) = &self.app_info else {
            return Ok(());
        };
        let write_type = if app_info.properties.contains(CharPropFlags::WRITE) {
            WriteType::WithResponse
        } else {
            WriteType::WithoutResponse
        };
        let write = self.link.peripheral().write(app_info, message, write_type);
        match time::timeout(GATT_TIMEOUT, write).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(ConnectionError::Unknown(e.to_string())),
            Err(_) => Err(ConnectionError::Timeout),
        }
    }

    pub fn peripheral_id(&self) -> P::Id {
        self.link.peripheral().id()
    }

    /**
     * Whether the link has a session (see `GattLink::is_link_up`).
     */
    pub fn is_link_up(&self) -> bool {
        self.link.is_link_up()
    }

    /**
     * `is_link_up`, and its changes: when a session starts or ends.
     */
    pub fn link_up_changes(&self) -> watch::Receiver<bool> {
        self.link.link_up_changes()
    }

    /**
     * Ends the session without disconnecting, and refuses every later connect, also through
     * clones.
     */
    pub fn close(&self) {
        self.link.close();
    }

    pub async fn disconnect(&self) -> Result<(), ConnectionError> {
        self.link.disconnect().await
    }
}

impl SessionHandler for ButtonPublisher {
    fn subscriptions(&self) -> &[Characteristic] {
        std::slice::from_ref(&self.button_state)
    }

    fn on_notification(&self, _session: u64, notification: ValueNotification) {
        if notification.uuid != OBC_BUTTON_STATE_UUID {
            return;
        }
        match parse_button_state(&notification.value) {
            Ok(changes) if !changes.is_empty() => {
                // Fails only without receivers, which then don't miss anything.
                let _ = self.buttons.send(changes);
            }
            Ok(_) => {}
            Err(e) => log::warn!(target: &LOGGER_TARGET, "Skipping button message: {e}"),
        }
    }
}

impl<P: gatt::GattPeripheral> GattService<P> for OpenBikeControlService<P> {
    const UUID: Uuid = OPEN_BIKE_CONTROL_SERVICE_UUID;
    const KIND: ServiceKind = ServiceKind::OpenBikeControl;

    fn from_service(peripheral: P, service: Service) -> Option<Self> {
        OpenBikeControlService::new(peripheral, service)
    }
}

#[async_trait]
impl<P: gatt::GattPeripheral> Link for OpenBikeControlService<P> {
    async fn is_connected(&self) -> bool {
        Link::is_connected(&self.link).await
    }

    async fn connect(&self) -> Result<(), ConnectionError> {
        Link::connect(&self.link).await
    }

    async fn on_connected(&self) {
        self.link.on_connected().await;
    }

    async fn on_disconnected(&self) {
        self.link.on_disconnected().await;
    }

    async fn on_link_lost(&self) {
        self.link.on_link_lost().await;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::{sleep, timeout};
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::link_supervisor::{no_link_drops, supervise_link};
    use crate::open_bike_control::encode_app_info;
    use crate::testing::{open_bike_control_service, Call, FakePeripheral};

    #[tokio::test(start_paused = true)]
    async fn connecting_subscribes_and_publishes_button_changes() {
        guard(async {
            let (obc, controller) = service();
            let mut buttons = obc.buttons();

            obc.connect().await.unwrap();
            controller.notify(OBC_BUTTON_STATE_UUID, &[0x01, 0x01, 0x01]);

            assert_eq!(
                controller.calls(),
                vec![
                    Call::Connect,
                    Call::Notifications,
                    Call::Subscribe(OBC_BUTTON_STATE_UUID),
                ]
            );
            assert_eq!(
                buttons.recv().await.unwrap(),
                vec![ButtonChange { id: 1, state: 1 }]
            );
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn malformed_and_empty_messages_are_skipped() {
        guard(async {
            let (obc, controller) = service();
            let mut buttons = obc.buttons();
            obc.connect().await.unwrap();

            controller.notify(OBC_BUTTON_STATE_UUID, &[0x01, 0x01]);
            controller.notify(OBC_BUTTON_STATE_UUID, &[0x01]);
            controller.notify(OBC_BUTTON_STATE_UUID, &[0x01, 0x33, 0x01]);

            assert_eq!(buttons.recv().await.unwrap()[0].id, 0x33);
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn app_info_is_written_to_its_characteristic() {
        guard(async {
            let (obc, controller) = service();
            obc.connect().await.unwrap();
            let message = encode_app_info("indoor-ride", "1.0", &[0x01]);

            obc.send_app_info(&message).await.unwrap();

            assert_eq!(
                controller.count(&Call::Write(OBC_APP_INFO_UUID, message)),
                1
            );
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn without_an_app_info_characteristic_nothing_is_written() {
        guard(async {
            let controller = FakePeripheral::new().with_id("fake-controller");
            let mut definition = open_bike_control_service();
            definition
                .characteristics
                .retain(|c| c.uuid != OBC_APP_INFO_UUID);
            let obc = OpenBikeControlService::new(controller.clone(), definition).unwrap();
            obc.connect().await.unwrap();

            obc.send_app_info(&[0x04]).await.unwrap();

            assert!(!controller
                .calls()
                .iter()
                .any(|call| matches!(call, Call::Write(..))));
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_supervisor_reconnects_and_buttons_flow_again() {
        guard(async {
            let (obc, controller) = service();
            let mut buttons = obc.buttons();
            obc.connect().await.unwrap();
            let token = CancellationToken::new();
            tokio::spawn(supervise_link(obc.clone(), no_link_drops(), token.clone()));
            sleep(Duration::from_millis(10)).await;

            controller.drop_link();
            until(|| !obc.is_link_up()).await;
            until(|| controller.count(&Call::Subscribe(OBC_BUTTON_STATE_UUID)) == 2).await;
            controller.notify(OBC_BUTTON_STATE_UUID, &[0x01, 0x02, 0x01]);

            assert_eq!(buttons.recv().await.unwrap()[0].id, 0x02);
            token.cancel();
        })
        .await;
    }

    #[test]
    fn a_service_without_a_notifying_button_state_is_none() {
        let mut definition = open_bike_control_service();
        definition.characteristics = definition
            .characteristics
            .into_iter()
            .map(|mut c| {
                c.properties = CharPropFlags::READ;
                c
            })
            .collect();

        assert!(OpenBikeControlService::new(FakePeripheral::new(), definition).is_none());
    }

    fn service() -> (OpenBikeControlService<FakePeripheral>, FakePeripheral) {
        let controller = FakePeripheral::new().with_id("fake-controller");
        let obc =
            OpenBikeControlService::new(controller.clone(), open_bike_control_service()).unwrap();
        (obc, controller)
    }

    async fn until(condition: impl Fn() -> bool) {
        while !condition() {
            sleep(Duration::from_millis(10)).await;
        }
    }

    async fn guard(test: impl std::future::Future<Output = ()>) {
        timeout(Duration::from_secs(60), test)
            .await
            .expect("deadlock or hang");
    }
}
