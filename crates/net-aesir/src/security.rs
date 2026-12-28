//! One locally selected server identity across all QUIC handoffs.
use std::sync::Arc;

use bevy::prelude::*;
use bevy_auto_plugin::prelude::{auto_add_system, auto_init_resource};
use bevy_quinnet::client::{
    ClientConnectionConfiguration, ClientConnectionConfigurationDefaultables, QuinnetClient,
    certificate::{
        CertInteractionEvent, CertVerificationStatus, CertVerifierAction, CertVerifierBehaviour,
        CertificateVerificationMode, KnownHosts, TrustOnFirstUseConfig,
    },
    connection::ClientAddrConfiguration,
};
use net_contract::commands::ServerTrust;
use rustls::{
    RootCertStore,
    client::{WebPkiServerVerifier, danger::ServerCertVerifier},
    pki_types::{CertificateDer, ServerName, UnixTime, pem::PemObject},
};

#[derive(Default, Resource)]
#[auto_init_resource(plugin = crate::AesirNetPlugin)]
pub struct SessionSecurity(Option<Policy>);

enum Policy {
    Development,
    Public(ServerName<'static>),
    Private(ServerName<'static>, Arc<WebPkiServerVerifier>),
}

impl Policy {
    fn new(trust: &ServerTrust) -> Result<Self, String> {
        let name = |s: &String| {
            ServerName::try_from(s.clone()).map_err(|_| "Invalid TLS server name".to_owned())
        };
        match trust {
            ServerTrust::Development => Ok(Self::Development),
            ServerTrust::PublicCa { server_name } => Ok(Self::Public(name(server_name)?)),
            ServerTrust::PrivateCa {
                server_name,
                ca_pem,
            } => {
                let mut roots = RootCertStore::empty();
                for cert in CertificateDer::pem_slice_iter(ca_pem) {
                    roots
                        .add(cert.map_err(|e| format!("Invalid CA PEM: {e}"))?)
                        .map_err(|e| format!("Invalid CA certificate: {e}"))?;
                }
                let verifier = WebPkiServerVerifier::builder_with_provider(
                    Arc::new(roots),
                    Arc::new(rustls::crypto::aws_lc_rs::default_provider()),
                )
                .build()
                .map_err(|e| format!("Invalid CA configuration: {e}"))?;
                Ok(Self::Private(name(server_name)?, verifier))
            }
        }
    }
}

impl SessionSecurity {
    pub fn login(
        &mut self,
        client: &mut QuinnetClient,
        addr: &str,
        trust: &ServerTrust,
    ) -> Result<(), String> {
        self.0 = None;
        self.0 = Some(Policy::new(trust)?);
        self.connect(client, addr)
    }

    pub fn connect(&self, client: &mut QuinnetClient, addr: &str) -> Result<(), String> {
        let mut addr_config = ClientAddrConfiguration::from_strings(addr, "0.0.0.0:0")
            .map_err(|e| format!("Invalid server address: {e}"))?;
        let cert_mode = match self.0.as_ref().ok_or("Missing login trust policy")? {
            Policy::Development => {
                warn!("Development connection to {addr}: server identity is NOT verified");
                CertificateVerificationMode::SkipVerification
            }
            Policy::Public(name) => {
                addr_config.server_hostname = name.to_str().into_owned();
                CertificateVerificationMode::SignedByCertificateAuthority
            }
            Policy::Private(name, _) => {
                addr_config.server_hostname = name.to_str().into_owned();
                // Quinnet exposes the chain through this hook. Never learn or persist fingerprints.
                CertificateVerificationMode::TrustOnFirstUse(TrustOnFirstUseConfig {
                    known_hosts: KnownHosts::Store(Default::default()),
                    verifier_behaviour: [(
                        CertVerificationStatus::UnknownCertificate,
                        CertVerifierBehaviour::RequestClientAction,
                    )]
                    .into(),
                })
            }
        };
        client.close_all_connections();
        client
            .open_connection(ClientConnectionConfiguration {
                addr_config,
                cert_mode,
                defaultables: ClientConnectionConfigurationDefaultables {
                    send_channels_cfg: crate::channels::send_channels_config(),
                    ..Default::default()
                },
            })
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

/// Quinnet pauses TLS until we answer. Reject stale events even during reconnects.
#[auto_add_system(plugin = crate::AesirNetPlugin, schedule = Update)]
fn verify_private_server(
    mut requests: MessageReader<CertInteractionEvent>,
    client: Res<QuinnetClient>,
    security: Res<SessionSecurity>,
) {
    for request in requests.read() {
        let mut action = CertVerifierAction::AbortConnection;
        if client.get_default_connection() == Some(request.connection_id)
            && let Some(Policy::Private(name, verifier)) = &security.0
            && let Some((leaf, intermediates)) = request.info.certificate_chain.split_first()
        {
            match verifier.verify_server_cert(leaf, intermediates, name, &[], UnixTime::now()) {
                Ok(_) => action = CertVerifierAction::TrustOnce,
                Err(err) => error!(
                    "Private CA verification failed for {}: {err}",
                    name.to_str()
                ),
            }
        }
        if let Err(err) = request.apply_cert_verifier_action(action) {
            warn!("Certificate request no longer active: {err:?}");
        }
    }
}

#[cfg(test)]
mod tests;
