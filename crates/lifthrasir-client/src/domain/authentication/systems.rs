use bevy::prelude::*;
use bevy_auto_plugin::prelude::{auto_add_system, auto_init_resource};
use net_contract::commands::{ConnectCharServer, ConnectLogin, Logout};
use secrecy::ExposeSecret;

use crate::domain::authentication::{events::*, models::*};
#[cfg(not(target_arch = "wasm32"))]
use crate::infrastructure::config::ClientConfig;
use crate::{
    core::{StartupStatus, state::GameState},
    domain::system_sets::AuthenticationSystems,
    infrastructure::config::TrustedLogin,
    presentation::ui::events::{LoginAttemptEvent, ServerSelectedEvent},
};
use net_contract::dto::NetworkError;
use net_contract::events::{LoginAccepted, LoginRefused};
use net_contract::state::UserSession;

/// System to handle login attempts from the UI
///
/// When a user submits login credentials via the UI, this system:
/// 1. Opens a QUIC connection to the login server
/// 2. Arms the login state machine with the credentials
/// 3. Emits a LoginAttemptStartedEvent for UI feedback
///
/// The response (success/failure) is handled by other systems that listen
/// to LoginAccepted and LoginRefused protocol events.
#[auto_add_system(
    plugin = crate::domain::authentication::plugin::AuthenticationPlugin,
    schedule = Update,
    config(in_set = AuthenticationSystems::LoginAttempt)
)]
pub fn handle_login_attempts(
    mut login_attempts: MessageReader<LoginAttemptEvent>,
    mut login_started_events: MessageWriter<LoginAttemptStartedEvent>,
    mut connect_login: MessageWriter<ConnectLogin>,
    auth_context: Res<AuthenticationContext>,
) {
    for attempt in login_attempts.read() {
        let Some(trust) = &auth_context.trust else {
            error!("Cannot log in without a configured server trust policy");
            continue;
        };
        let server_address = &auth_context.server_config.login_server_address;
        let client_version = auth_context.server_config.client_version;
        let username = &attempt.username;
        let password = attempt.password.expose_secret();

        info!("Login attempt for user: {}", username);
        debug!("Requesting QUIC login to server: {}", server_address);

        connect_login.write(ConnectLogin {
            address: server_address.clone(),
            trust: trust.clone(),
            username: username.clone(),
            password: password.to_string(),
            client_version,
            build: "lifthrasir".to_string(),
        });

        login_started_events.write(LoginAttemptStartedEvent {
            username: username.clone(),
        });
    }
}

/// System to handle successful login from protocol layer
///
/// When the login server accepts the login (LoginResponse proto),
/// the QUIC drain system emits a LoginAccepted event. This system:
/// 1. Creates a UserSession with the login tokens
/// 2. Inserts it as a resource
/// 3. Transitions to ServerSelection state
#[auto_add_system(
    plugin = crate::domain::authentication::plugin::AuthenticationPlugin,
    schedule = Update,
    config(in_set = AuthenticationSystems::LoginResponse)
)]
pub fn handle_login_accepted(
    mut protocol_events: MessageReader<LoginAccepted>,
    mut domain_events: MessageWriter<LoginSuccessEvent>,
    mut next_state: ResMut<NextState<GameState>>,
    mut commands: Commands,
) {
    for event in protocol_events.read() {
        info!("Login accepted for account_id: {}", event.account_id);
        debug!("Server list contains {} servers", event.server_list.len());

        let session = UserSession::from(event);

        debug!(
            "Inserting UserSession resource with {} server(s)",
            session.server_list.len()
        );

        commands.insert_resource(session.clone());
        domain_events.write(LoginSuccessEvent { session });

        next_state.set(GameState::ServerSelection);
    }
}

/// System to handle failed login from protocol layer
///
/// When the login server refuses the login (LoginFailed proto),
/// the QUIC drain system emits a LoginRefused event. This system:
/// 1. Logs the error
/// 2. Emits a LoginFailureEvent for UI feedback
/// 3. Returns to Login state
#[auto_add_system(
    plugin = crate::domain::authentication::plugin::AuthenticationPlugin,
    schedule = Update,
    config(in_set = AuthenticationSystems::LoginResponse)
)]
pub fn handle_login_refused(
    mut protocol_events: MessageReader<LoginRefused>,
    mut domain_events: MessageWriter<LoginFailureEvent>,
    mut next_state: ResMut<NextState<GameState>>,
) {
    for event in protocol_events.read() {
        warn!("Login refused with error code: {}", event.error_code);

        let reason = if event.error_message.is_empty() {
            format!("Login refused by server (error code: {})", event.error_code)
        } else {
            event.error_message.clone()
        };

        domain_events.write(LoginFailureEvent {
            error: NetworkError::AuthenticationFailed { reason },
            username: event.username.clone(),
        });

        next_state.set(GameState::Login);
    }
}

/// Ends the account session whenever the client returns to the login screen (log
/// out, back from server select, a disconnect): drops the stale `UserSession` and
/// asks the adapter to close its connections.
#[auto_add_system(
    plugin = crate::domain::authentication::plugin::AuthenticationPlugin,
    schedule = OnEnter(GameState::Login)
)]
pub fn end_session(mut commands: Commands, mut logout: MessageWriter<Logout>) {
    commands.remove_resource::<UserSession>();
    logout.write(Logout);
}

// ============================================================================
// Configuration and Client Initialization Systems
// ============================================================================

/// Resource to hold the client config handle
#[cfg(not(target_arch = "wasm32"))]
#[derive(Resource)]
struct ClientConfigHandle(Handle<ClientConfig>);

/// Resource to track if config is already loaded
#[derive(Resource, Default)]
#[auto_init_resource(plugin = crate::domain::authentication::plugin::AuthenticationPlugin)]
struct ConfigLoaded(bool);

/// Local desktop installations load login configuration from the content source.
#[cfg(not(target_arch = "wasm32"))]
#[auto_add_system(
    plugin = crate::domain::authentication::plugin::AuthenticationPlugin,
    schedule = Update,
    config(
        in_set = AuthenticationSystems::ConfigLoading,
        run_if = in_state(GameState::Bootstrapping)
    )
)]
fn load_client_config(
    mut commands: Commands,
    startup: Option<Res<StartupStatus>>,
    trusted: Option<Res<TrustedLogin>>,
    asset_server: Res<AssetServer>,
    config_handle: Option<Res<ClientConfigHandle>>,
) {
    if startup.is_none() && trusted.is_none() && config_handle.is_none() {
        let handle = asset_server.load::<ClientConfig>("ro://config/clientinfo.toml");
        commands.insert_resource(ClientConfigHandle(handle));
        debug!("Loading client configuration from config/clientinfo.toml");
    }
}

/// System to check if config is loaded and apply it
#[auto_add_system(
    plugin = crate::domain::authentication::plugin::AuthenticationPlugin,
    schedule = Update,
    config(
        in_set = AuthenticationSystems::ConfigLoading,
        run_if = in_state(GameState::Bootstrapping)
    )
)]
#[allow(clippy::too_many_arguments)]
fn check_client_config_loaded(
    startup: Option<Res<StartupStatus>>,
    #[cfg(not(target_arch = "wasm32"))] config_handle: Option<Res<ClientConfigHandle>>,
    #[cfg(not(target_arch = "wasm32"))] client_configs: Res<Assets<ClientConfig>>,
    #[cfg(not(target_arch = "wasm32"))] asset_server: Res<AssetServer>,
    #[cfg(not(target_arch = "wasm32"))] source: Option<
        Res<lifthrasir_assets::source::SharedCompositeAssetSource>,
    >,
    trusted: Option<Res<TrustedLogin>>,
    mut config_loaded: ResMut<ConfigLoaded>,
    mut auth_context: ResMut<AuthenticationContext>,
    mut next_state: ResMut<NextState<GameState>>,
) {
    if config_loaded.0
        || startup
            .as_deref()
            .is_some_and(|s| *s != StartupStatus::Ready || trusted.is_none())
    {
        return;
    }
    let (server, trust) = match trusted.as_deref() {
        Some(login) => (&login.server, login.trust.clone()),
        #[cfg(target_arch = "wasm32")]
        None => return,
        #[cfg(not(target_arch = "wasm32"))]
        None => {
            let Some(handle) = config_handle else {
                return;
            };
            let Some(config) = client_configs.get(&handle.0) else {
                if let bevy::asset::LoadState::Failed(err) = asset_server.load_state(handle.0.id())
                {
                    panic!("Invalid ro://config/clientinfo.toml: {err}");
                }
                return;
            };
            let trust = config
                .server
                .trust(
                    source
                        .as_deref()
                        .expect("Local login requires the ro:// source"),
                )
                .unwrap_or_else(|e| panic!("Invalid server security configuration: {e}"));
            (&config.server, trust)
        }
    };
    auth_context.trust = Some(trust);
    auth_context.server_config = ServerConfiguration {
        login_server_address: server.to_address(),
        client_version: server.client_version,
        default_port: server.port,
    };

    info!(
        "Client configured - Server: {}, Version: {}",
        auth_context.server_config.login_server_address, auth_context.server_config.client_version
    );

    // Mark as loaded to prevent repeated execution
    config_loaded.0 = true;

    next_state.set(GameState::Login);
}

// ============================================================================
// Server Selection System
// ============================================================================

/// System that handles server selection events
///
/// Updates the session and connects to character server
#[auto_add_system(
    plugin = crate::domain::authentication::plugin::AuthenticationPlugin,
    schedule = Update,
    config(in_set = AuthenticationSystems::ServerSelection)
)]
pub fn handle_server_selection(
    mut commands: Commands,
    mut server_events: MessageReader<ServerSelectedEvent>,
    session: Option<Res<UserSession>>,
    mut connect_char: MessageWriter<ConnectCharServer>,
) {
    let Some(mut session) = session.map(|s| s.clone()) else {
        return;
    };

    for event in server_events.read() {
        info!("Server selected: {}", event.server.name);

        session.selected_server = Some(event.server.clone());

        commands.insert_resource(session.clone());

        let ip_bytes = event.server.ip.to_be_bytes();
        let server_ip = format!(
            "{}.{}.{}.{}",
            ip_bytes[0], ip_bytes[1], ip_bytes[2], ip_bytes[3]
        );
        let address = format!("{}:{}", server_ip, event.server.port);

        info!("Connecting to character server at {}", address);

        connect_char.write(ConnectCharServer {
            address,
            account_id: session.tokens.account_id,
            login_id1: session.tokens.login_id1,
            login_id2: session.tokens.login_id2,
            sex: session.sex as u32,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::infrastructure::config::{Security, trusted_login};
    use net_contract::commands::ServerTrust;

    #[test]
    fn blocked_startup_never_enters_login() {
        use crate::core::StartupStatus;
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            bevy::state::app::StatesPlugin,
        ))
        .init_asset::<ClientConfig>()
        .init_resource::<AuthenticationContext>()
        .init_resource::<ConfigLoaded>()
        .init_state::<GameState>()
        .add_systems(
            Update,
            (load_client_config, check_client_config_loaded)
                .chain()
                .run_if(in_state(GameState::Bootstrapping)),
        );
        for status in [
            StartupStatus::Checking,
            StartupStatus::Downloading {
                path: "ui/login".into(),
                done: 1,
                total: 2,
                bytes_per_sec: 1,
            },
            StartupStatus::Blocked("offline".into()),
            StartupStatus::Ready,
        ] {
            app.insert_resource(status).update();
            assert!(!app.world().contains_resource::<ClientConfigHandle>());
            assert!(!app.world().resource::<ConfigLoaded>().0);
        }
        let mut config = ClientConfig::default();
        config.server.ip = "game.example".into();
        config.server.security = Some(Security::PublicCa {
            server_name: "game.example".into(),
        });
        app.insert_resource(StartupStatus::Blocked("stale".into()))
            .insert_resource(trusted_login(config, None).unwrap())
            .update();
        app.insert_resource(StartupStatus::Checking).update();
        assert_eq!(
            app.world().resource::<State<GameState>>().get(),
            &GameState::Bootstrapping
        );
        assert!(!app.world().resource::<ConfigLoaded>().0);
        app.insert_resource(StartupStatus::Ready).update();
        app.update();
        assert_eq!(
            app.world().resource::<State<GameState>>().get(),
            &GameState::Login
        );
        assert!(app.world().resource::<ConfigLoaded>().0);
        assert!(matches!(
            app.world().resource::<NextState<GameState>>(),
            NextState::Unchanged
        ));
    }

    #[test]
    fn online_login_ignores_asset_trust() {
        use lifthrasir_assets::source::{
            CompositeAssetSource, SharedCompositeAssetSource, data_folder::DataFolderSource,
        };
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("ca.pem"), b"content").unwrap();
        let mut composite = CompositeAssetSource::new();
        composite.add_source(Box::new(DataFolderSource::new(dir.path())));
        let source =
            SharedCompositeAssetSource(std::sync::Arc::new(std::sync::RwLock::new(composite)));
        let mut config = ClientConfig::default();
        config.server.ip = "game.example".into();
        config.server.security = Some(Security::PrivateCa {
            server_name: "game.example".into(),
            ca_certificate: "ca.pem".into(),
        });
        assert!(
            matches!(config.server.trust(&source).unwrap(),ServerTrust::PrivateCa{ca_pem,..} if ca_pem == b"content")
        );
        assert!(trusted_login(config.clone(), None).is_err());
        let login = trusted_login(config.clone(), Some(b"installed".to_vec())).unwrap();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<ClientConfig>()
            .init_resource::<AuthenticationContext>()
            .init_resource::<ConfigLoaded>()
            .init_resource::<NextState<GameState>>()
            .insert_resource(login)
            .add_systems(
                Update,
                (load_client_config, check_client_config_loaded).chain(),
            );
        app.update();
        assert!(!app.world().contains_resource::<ClientConfigHandle>());
        let auth = app.world().resource::<AuthenticationContext>();
        assert_eq!(auth.server_config.login_server_address, "game.example:6900");
        assert!(
            matches!(&auth.trust,Some(ServerTrust::PrivateCa{ca_pem,..}) if ca_pem == b"installed")
        );
        assert!(matches!(
            app.world().resource::<NextState<GameState>>(),
            NextState::Pending(GameState::Login)
        ));

        let mut local = App::new();
        local
            .add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<ClientConfig>()
            .init_resource::<AuthenticationContext>()
            .init_resource::<ConfigLoaded>()
            .init_resource::<NextState<GameState>>()
            .insert_resource(source)
            .add_systems(Update, check_client_config_loaded);
        let handle = local
            .world_mut()
            .resource_mut::<Assets<ClientConfig>>()
            .add(config);
        local.insert_resource(ClientConfigHandle(handle)).update();
        assert!(matches!(
            local.world().resource::<NextState<GameState>>(),
            NextState::Pending(GameState::Login)
        ));
        assert!(
            matches!(&local.world().resource::<AuthenticationContext>().trust,Some(ServerTrust::PrivateCa{ca_pem,..}) if ca_pem == b"content")
        );
    }

    #[test]
    fn online_development_is_explicit() {
        let mut config = ClientConfig::default();
        assert!(matches!(
            trusted_login(config.clone(), None).unwrap().trust,
            ServerTrust::PublicCa { .. }
        ));
        config.server.security = Some(Security::PublicCa {
            server_name: "login.example".into(),
        });
        assert!(
            matches!(trusted_login(config.clone(),None).unwrap().trust,ServerTrust::PublicCa{server_name} if server_name=="login.example")
        );
        config.server.security = Some(Security::Development);
        assert!(matches!(
            trusted_login(config, None).unwrap().trust,
            ServerTrust::Development
        ));
    }

    #[test]
    fn end_session_drops_the_session_and_requests_logout() {
        let mut app = App::new();
        app.add_message::<Logout>();
        app.insert_resource(UserSession::from(&LoginAccepted {
            account_id: 1,
            login_id1: 0,
            login_id2: 0,
            sex: 0,
            server_list: vec![],
            username: "hero".to_string(),
            auth_token: String::new(),
            server_time: 0,
        }));
        app.add_systems(Update, end_session);

        app.update();

        assert!(!app.world().contains_resource::<UserSession>());
        assert_eq!(app.world().resource::<Messages<Logout>>().len(), 1);
    }
}
