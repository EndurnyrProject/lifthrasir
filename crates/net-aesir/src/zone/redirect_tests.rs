//! One client against loopback zones, with the test standing in for the domain.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_quinnet::client::QuinnetClient;
use bevy_quinnet::client::connection::ConnectionEvent;
use bevy_quinnet::server::certificate::CertificateRetrievalMode;
use bevy_quinnet::server::{
    EndpointAddrConfiguration, QuinnetServer, QuinnetServerPlugin, ServerEndpointConfiguration,
    ServerEndpointConfigurationDefaultables,
};
use bevy_quinnet::shared::ClientId;
use net_contract::commands::{ConnectZone, LocalMapLoaded, LocalPlayerReady, ServerTrust};
use net_contract::events::{
    MapChangeRequested, ZoneDisconnected, ZoneEntered, ZoneServerInfoReceived,
};
use net_contract::state::ZoneSessionGeneration;

use super::flow::handshake::{zone_drain_control, zone_send_hello};
use super::{QuicZoneState, ZonePhase};
use crate::channels::{self, CONTROL};
use crate::dispatch::IncomingMessage;
use crate::envelope::{self, Body};
use crate::proto::aesir::net;
use crate::security::SessionSecurity;
use crate::send::lifecycle::reset_handshake_on_warp;

struct Zone {
    app: App,
    address: String,
    client: Option<ClientId>,
    accepts_hello: bool,
    accepts_auth: bool,
    received: Vec<(u32, Body)>,
}

impl Zone {
    fn start() -> Self {
        let mut app = App::new();
        app.add_plugins(QuinnetServerPlugin::default());
        let mut server = app.world_mut().resource_mut::<QuinnetServer>();
        server
            .start_endpoint(ServerEndpointConfiguration {
                addr_config: EndpointAddrConfiguration::from_string("127.0.0.1:0").unwrap(),
                cert_mode: CertificateRetrievalMode::GenerateSelfSigned {
                    server_hostname: "zone".into(),
                },
                defaultables: ServerEndpointConfigurationDefaultables {
                    send_channels_cfg: channels::send_channels_config(),
                    ..default()
                },
            })
            .unwrap();
        let address = server.endpoint().local_addr().to_string();
        Self {
            app,
            address,
            client: None,
            accepts_hello: true,
            accepts_auth: true,
            received: Vec::new(),
        }
    }

    fn send(&mut self, body: Body) {
        let client = self.client.expect("a connected client");
        self.app
            .world_mut()
            .resource_mut::<QuinnetServer>()
            .endpoint_mut()
            .send_payload_on(client, CONTROL, envelope::encode(0, body))
            .unwrap();
    }

    fn hang_up(&mut self) {
        let client = self.client.take().expect("a connected client");
        self.app
            .world_mut()
            .resource_mut::<QuinnetServer>()
            .endpoint_mut()
            .disconnect_client(client)
            .unwrap();
    }

    fn next_payload(&mut self) -> Option<bytes::Bytes> {
        let mut server = self.app.world_mut().resource_mut::<QuinnetServer>();
        let endpoint = server.endpoint_mut();
        let (client, payload) = endpoint
            .clients()
            .into_iter()
            .find_map(|client| Some((client, endpoint.try_receive_payload(client, CONTROL)?)))?;
        self.client = Some(client);
        Some(payload)
    }

    fn update(&mut self) {
        self.app.update();
        while let Some(payload) = self.next_payload() {
            let message = envelope::decode(&payload).unwrap();
            let body = message.body.unwrap();
            self.received.push((message.seq, body.clone()));
            match body {
                Body::Hello(_) => self.send(Body::HelloAck(net::HelloAck {
                    accepted: self.accepts_hello,
                    ..default()
                })),
                Body::SessionAuth(_) if self.accepts_auth => {
                    self.send(Body::EnterAck(net::EnterAck {
                        x: 50,
                        y: 60,
                        ..default()
                    }));
                }
                Body::SessionAuth(_) => self.hang_up(),
                Body::TimeSync(_) => self.send(Body::TimeSyncAck(default())),
                _ => {}
            }
        }
    }

    fn maps_loaded(&self) -> usize {
        self.received
            .iter()
            .filter(|(_, body)| matches!(body, Body::MapLoaded(_)))
            .count()
    }
}

fn connect(zone: &Zone, map_name: &str, token: u8) -> ConnectZone {
    ConnectZone {
        address: zone.address.clone(),
        account_id: 1,
        login_id1: 2,
        login_id2: 3,
        sex: 1,
        char_id: 42,
        zone_auth_token: vec![token; 32],
        map_name: map_name.into(),
    }
}

fn redirect() -> Body {
    Body::ZoneServerInfo(net::ZoneServerInfo {
        char_id: 42,
        map_name: "geffen".into(),
        ip: "127.0.0.1".into(),
        port: 5122,
        auth_token: vec![8; 32],
    })
}

/// What the domain reads, kept past the message buffers' two frames.
#[derive(Resource, Default)]
struct Seen {
    entered: usize,
    redirects: usize,
    disconnects: Vec<String>,
}

fn record(
    mut seen: ResMut<Seen>,
    mut entered: MessageReader<ZoneEntered>,
    mut redirects: MessageReader<ZoneServerInfoReceived>,
    mut disconnects: MessageReader<ZoneDisconnected>,
) {
    seen.entered += entered.read().count();
    seen.redirects += redirects.read().count();
    seen.disconnects
        .extend(disconnects.read().map(|event| event.reason.clone()));
}

fn client(zone: &Zone) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        net_contract::NetContractPlugin,
        crate::AesirNetPlugin,
    ))
    .init_resource::<Seen>()
    .add_systems(Last, record);
    app.world_mut()
        .resource_scope(|world, mut security: Mut<SessionSecurity>| {
            security
                .login(
                    &mut world.resource_mut::<QuinnetClient>(),
                    &zone.address,
                    &ServerTrust::Development,
                )
                .unwrap();
        });
    app
}

fn step(app: &mut App, zones: &mut [&mut Zone]) {
    for zone in zones {
        zone.update();
    }
    app.update();
    std::thread::sleep(Duration::from_millis(2));
}

fn settle(app: &mut App, zones: &mut [&mut Zone]) {
    for _ in 0..50 {
        step(app, zones);
    }
}

fn wait_for(app: &mut App, zones: &mut [&mut Zone], done: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !done(app) {
        step(app, zones);
        assert!(Instant::now() < deadline, "the zone session stalled");
    }
}

fn phase(app: &App) -> ZonePhase {
    app.world().resource::<QuicZoneState>().phase
}

fn enter(app: &mut App, zone: &mut Zone, map_name: &str, token: u8) {
    let entered = app.world().resource::<Seen>().entered;
    app.world_mut()
        .write_message(connect(zone, map_name, token));
    wait_for(app, &mut [zone], |app| {
        app.world().resource::<Seen>().entered > entered
    });
}

#[test]
fn redirect_reuses_the_login_on_a_fresh_connection_without_a_disconnect() {
    let (mut east, mut west) = (Zone::start(), Zone::start());
    let mut app = client(&east);
    enter(&mut app, &mut east, "prontera", 7);
    app.world_mut().write_message(LocalMapLoaded);
    app.world_mut().write_message(LocalPlayerReady);
    wait_for(&mut app, &mut [&mut east], |app| {
        phase(app) == ZonePhase::Playing
    });

    east.send(redirect());
    wait_for(&mut app, &mut [&mut east], |app| {
        app.world().resource::<Seen>().redirects == 1
    });
    east.hang_up();
    settle(&mut app, &mut [&mut east]);
    assert!(app.world().resource::<Seen>().disconnects.is_empty());

    enter(&mut app, &mut west, "geffen", 8);
    settle(&mut app, &mut [&mut east, &mut west]);
    let auth = Body::SessionAuth(net::SessionAuth {
        account_id: 1,
        login_id1: 2,
        login_id2: 3,
        sex: 1,
        char_id: 42,
        zone_auth_token: vec![8; 32],
    });
    assert!(matches!(west.received[0], (0, Body::Hello(_))));
    assert_eq!(west.received[1], (1, auth));
    assert!(
        matches!(west.received[2..], [(2, Body::TimeSync(_))]),
        "a new clock probe and nothing else before the map is loaded: {:?}",
        west.received
    );
    assert_eq!(
        *app.world().resource::<ZoneSessionGeneration>(),
        ZoneSessionGeneration(2)
    );

    app.world_mut().write_message(LocalMapLoaded);
    app.world_mut().write_message(LocalPlayerReady);
    settle(&mut app, &mut [&mut west]);
    assert_eq!(west.maps_loaded(), 1);
    assert_eq!(phase(&app), ZonePhase::Playing);
    assert!(app.world().resource::<Seen>().disconnects.is_empty());
}

#[test]
fn second_move_replaces_an_unfinished_load() {
    let (mut east, mut west) = (Zone::start(), Zone::start());
    let mut app = client(&east);
    enter(&mut app, &mut east, "prontera", 7);
    app.world_mut().write_message(LocalPlayerReady);

    // Each load finishes in the frame its replacement arrives.
    let superseded = |app: &mut App, body: Body| {
        app.world_mut().write_message(LocalMapLoaded);
        app.world_mut().write_message(IncomingMessage {
            channel: CONTROL,
            sequence: 9,
            body,
        });
    };
    superseded(&mut app, Body::MapMove(net::MapMove::default()));
    settle(&mut app, &mut [&mut east]);
    assert_eq!(east.maps_loaded(), 0);

    superseded(&mut app, redirect());
    settle(&mut app, &mut [&mut east]);
    assert_eq!(east.maps_loaded(), 0);

    enter(&mut app, &mut west, "geffen", 8);
    app.world_mut().write_message(LocalPlayerReady);
    settle(&mut app, &mut [&mut west]);
    assert_eq!(west.maps_loaded(), 0);
    app.world_mut().write_message(LocalMapLoaded);
    settle(&mut app, &mut [&mut west]);
    assert_eq!((east.maps_loaded(), west.maps_loaded()), (0, 1));
    assert!(app.world().resource::<Seen>().disconnects.is_empty());
}

#[test]
fn a_move_before_the_zone_accepts_the_session_opens_no_way_to_a_redirect() {
    let mut east = Zone::start();
    let mut app = client(&east);
    app.world_mut().write_message(connect(&east, "prontera", 7));
    wait_for(&mut app, &mut [&mut east], |app| {
        phase(app) == ZonePhase::AuthSent
    });

    // The zone has not read the login yet.
    for body in [Body::MapMove(default()), redirect()] {
        app.world_mut().write_message(IncomingMessage {
            channel: CONTROL,
            sequence: 9,
            body,
        });
        app.update();
        assert_eq!(phase(&app), ZonePhase::AuthSent);
    }
    let moves = app.world().resource::<Messages<MapChangeRequested>>();
    assert!(moves.is_empty());
    assert_eq!(app.world().resource::<Seen>().redirects, 0);

    wait_for(&mut app, &mut [&mut east], |app| {
        app.world().resource::<Seen>().entered == 1
    });
    east.send(Body::MapMove(default()));
    wait_for(&mut app, &mut [&mut east], |app| {
        !app.world()
            .resource::<Messages<MapChangeRequested>>()
            .is_empty()
    });
    east.send(redirect());
    wait_for(&mut app, &mut [&mut east], |app| {
        app.world().resource::<Seen>().redirects == 1
    });
    assert!(app.world().resource::<Seen>().disconnects.is_empty());
}

#[test]
fn failed_reconnect_reports_one_disconnect() {
    for (accepts_hello, accepts_auth, reachable) in [
        (true, true, false),
        (false, true, true),
        (true, false, true),
    ] {
        let (mut east, mut west) = (Zone::start(), Zone::start());
        (west.accepts_hello, west.accepts_auth) = (accepts_hello, accepts_auth);
        let mut app = client(&east);
        enter(&mut app, &mut east, "prontera", 7);
        east.send(redirect());
        wait_for(&mut app, &mut [&mut east], |app| {
            app.world().resource::<Seen>().redirects == 1
        });

        let mut command = connect(&west, "geffen", 8);
        if !reachable {
            command.address = "not an address".into();
        }
        app.world_mut().write_message(command);
        wait_for(&mut app, &mut [&mut east, &mut west], |app| {
            !app.world().resource::<Seen>().disconnects.is_empty()
        });
        if !reachable {
            east.hang_up();
        }
        settle(&mut app, &mut [&mut east, &mut west]);
        assert_eq!(app.world().resource::<Seen>().disconnects.len(), 1);
    }
}

/// The handshake message whose send fails.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
enum Unsendable {
    Hello,
    SessionAuth,
    MapLoaded,
}

/// Closes the control channel in the frame the message is due.
fn close_control_channel(
    unsendable: Res<Unsendable>,
    mut connected: MessageReader<ConnectionEvent>,
    mut incoming: MessageReader<IncomingMessage>,
    mut maps_loaded: MessageReader<LocalMapLoaded>,
    mut client: ResMut<QuinnetClient>,
) {
    let connected = connected.read().count() > 0;
    let greeted = incoming
        .read()
        .any(|message| matches!(message.body, Body::HelloAck(_)));
    let map_loaded = maps_loaded.read().count() > 0;
    let due = match *unsendable {
        Unsendable::Hello => connected,
        Unsendable::SessionAuth => greeted,
        Unsendable::MapLoaded => map_loaded,
    };
    if due {
        client.connection_mut().close_channel(CONTROL).unwrap();
    }
}

#[test]
fn failed_handshake_send_reports_one_disconnect() {
    for unsendable in [
        Unsendable::Hello,
        Unsendable::SessionAuth,
        Unsendable::MapLoaded,
    ] {
        let mut zone = Zone::start();
        let mut app = client(&zone);
        app.insert_resource(unsendable).add_systems(
            Update,
            close_control_channel
                .before(zone_send_hello)
                .before(zone_drain_control)
                .before(reset_handshake_on_warp),
        );
        if unsendable == Unsendable::MapLoaded {
            enter(&mut app, &mut zone, "prontera", 7);
            settle(&mut app, &mut [&mut zone]);
            app.world_mut().write_message(LocalPlayerReady);
            app.world_mut().write_message(LocalMapLoaded);
        } else {
            app.world_mut().write_message(connect(&zone, "prontera", 7));
        }
        settle(&mut app, &mut [&mut zone]);
        assert_eq!(phase(&app), ZonePhase::Failed, "{unsendable:?}");
        zone.app
            .world_mut()
            .resource_mut::<QuinnetServer>()
            .endpoint_mut()
            .disconnect_all_clients();
        settle(&mut app, &mut [&mut zone]);
        let disconnects = &app.world().resource::<Seen>().disconnects;
        assert_eq!(disconnects.len(), 1, "{unsendable:?}: {disconnects:?}");
    }
}
