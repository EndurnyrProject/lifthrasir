use super::*;
use bevy_quinnet::{
    client::{
        QuinnetClientPlugin,
        connection::{ConnectionEvent, ConnectionFailedEvent},
    },
    server::{
        EndpointAddrConfiguration, QuinnetServer, QuinnetServerPlugin, ServerEndpointConfiguration,
        certificate::CertificateRetrievalMode,
    },
};
use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair, date_time_ymd};
use std::{
    fs,
    time::{Duration, Instant},
};

#[test]
fn invalid_private_root_never_opens_a_connection() {
    let mut app = App::new();
    app.add_plugins(QuinnetClientPlugin::default());
    let mut client = app.world_mut().resource_mut::<QuinnetClient>();
    let trust = ServerTrust::PrivateCa {
        server_name: "game.example".into(),
        ca_pem: b"not a CA".to_vec(),
    };
    let mut session = SessionSecurity::default();
    assert!(
        session
            .login(&mut client, "127.0.0.1:6900", &trust)
            .is_err()
    );
    assert!(client.get_default_connection().is_none());
}

fn handshake(server: &mut App, addr: &str, trust: ServerTrust) -> bool {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, QuinnetClientPlugin::default()))
        .add_systems(Update, verify_private_server);
    let mut session = SessionSecurity::default();
    session
        .login(
            &mut app.world_mut().resource_mut::<QuinnetClient>(),
            addr,
            &trust,
        )
        .unwrap();
    app.insert_resource(session);
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        server.update();
        app.update();
        if !app
            .world()
            .resource::<Messages<ConnectionEvent>>()
            .is_empty()
        {
            return true;
        }
        if !app
            .world()
            .resource::<Messages<ConnectionFailedEvent>>()
            .is_empty()
        {
            return false;
        }
        assert!(Instant::now() < deadline, "TLS handshake stalled");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn private_ca_authenticates_the_first_connection_and_rejects_bad_chains() {
    let dir = tempfile::tempdir().unwrap();
    let mut ca = CertificateParams::default();
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let key = KeyPair::generate().unwrap();
    let ca_pem = ca.self_signed(&key).unwrap().pem();
    let issuer = Issuer::new(ca, key);
    let key = KeyPair::generate().unwrap();
    let mut leaf = CertificateParams::new(vec!["game.example".into()]).unwrap();
    let private = |name: &str| ServerTrust::PrivateCa {
        server_name: name.into(),
        ca_pem: ca_pem.as_bytes().to_vec(),
    };
    let mut server_app = App::new();
    server_app.add_plugins(QuinnetServerPlugin::default());

    let cert_file = dir.path().join("cert.pem");
    let key_file = dir.path().join("key.pem");
    fs::write(&key_file, key.serialize_pem()).unwrap();
    for expired in [false, true] {
        if expired {
            leaf.not_after = date_time_ymd(2010, 1, 1);
        }
        fs::write(&cert_file, leaf.signed_by(&key, &issuer).unwrap().pem()).unwrap();
        server_app
            .world_mut()
            .resource_mut::<QuinnetServer>()
            .start_endpoint(ServerEndpointConfiguration {
                addr_config: EndpointAddrConfiguration::from_string("127.0.0.1:0").unwrap(),
                cert_mode: CertificateRetrievalMode::LoadFromFile {
                    cert_file: cert_file.display().to_string(),
                    key_file: key_file.display().to_string(),
                },
                defaultables: Default::default(),
            })
            .unwrap();
        let addr = server_app
            .world()
            .resource::<QuinnetServer>()
            .endpoint()
            .local_addr()
            .to_string();
        let mut handshake = |addr: &str, trust| handshake(&mut server_app, addr, trust);
        assert_eq!(handshake(&addr, private("game.example")), !expired);
        if !expired {
            assert!(!handshake(&addr, private("wrong.example")));
            let other = rcgen::generate_simple_self_signed(vec!["game.example".into()]).unwrap();
            assert!(!handshake(
                &addr,
                ServerTrust::PrivateCa {
                    server_name: "game.example".into(),
                    ca_pem: other.cert.pem().into_bytes()
                }
            ));
            assert!(!handshake(
                &addr,
                ServerTrust::PublicCa {
                    server_name: "game.example".into()
                }
            ));
            assert!(handshake(&addr, ServerTrust::Development));
        }
        server_app
            .world_mut()
            .resource_mut::<QuinnetServer>()
            .stop_endpoint()
            .unwrap();
    }
}
