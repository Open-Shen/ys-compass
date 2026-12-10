//! Router port mapping over UPnP-IGD.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use igd_next::aio::Gateway;
use igd_next::aio::tokio::{Tokio, search_gateway};
use igd_next::{AddPortError, GetExternalIpError, PortMappingProtocol, SearchError, SearchOptions};
use tokio::runtime::Handle;
use tokio::task::JoinHandle;
use tokio::time::sleep;
use tracing::{debug, warn};

use super::{Ports, lan};

const LEASE_SECS: u32 = 3600;
/// Half the lease, so one missed renewal still leaves time for the next.
const RENEW_EVERY: Duration = Duration::from_mins(30);
const DESCRIPTION: &str = "YS Compass Open Shen";

#[derive(Debug, thiserror::Error)]
pub enum UpnpError {
    #[error("no UPnP router answered: {0}")]
    Search(#[from] SearchError),
    #[error("the router didn't give its external address: {0}")]
    ExternalIp(#[from] GetExternalIpError),
    #[error("the router's external address {0} is behind carrier-grade NAT; use a tunnel")]
    CarrierGradeNat(IpAddr),
    #[error("the router refused the mapping: {0}")]
    AddPort(#[from] AddPortError),
    #[error("finding this machine's address toward the router: {0}")]
    Io(#[from] io::Error),
}

/// UDP game and TCP HTTP mapped to this machine, renewed until unmapped or dropped.
#[derive(Debug)]
pub struct PortMapping {
    gateway: Option<Gateway<Tokio>>,
    ports: Ports,
    external_ip: IpAddr,
    renew: JoinHandle<()>,
}

impl PortMapping {
    /// Finds the router and maps both ports to the same numbers outside.
    pub async fn map(ports: Ports) -> Result<Self, UpnpError> {
        let gateway = search_gateway(SearchOptions::default()).await?;
        let external_ip = gateway.get_external_ip().await?;
        if lan::is_behind_cgnat(external_ip) {
            return Err(UpnpError::CarrierGradeNat(external_ip));
        }

        let local_ip = lan::local_ip_toward(gateway.addr)?;
        let game = SocketAddr::new(local_ip, ports.game);
        add_one(&gateway, PortMappingProtocol::UDP, game).await?;
        // Only undo our own: a refused port may be another machine's mapping.
        let http = SocketAddr::new(local_ip, ports.http);
        if let Err(error) = add_one(&gateway, PortMappingProtocol::TCP, http).await {
            remove_one(&gateway, PortMappingProtocol::UDP, ports.game).await;
            return Err(error.into());
        }

        let renew = tokio::spawn(renew_forever(gateway.clone(), local_ip, ports));

        Ok(Self { gateway: Some(gateway), ports, external_ip, renew })
    }

    pub fn external_ip(&self) -> IpAddr {
        self.external_ip
    }

    /// Removes both mappings and waits for the router to answer.
    pub async fn unmap(mut self) {
        self.renew.abort();
        if let Some(gateway) = self.gateway.take() {
            remove_both(&gateway, self.ports).await;
        }
    }
}

impl Drop for PortMapping {
    fn drop(&mut self) {
        self.renew.abort();
        let Some(gateway) = self.gateway.take() else {
            return;
        };

        // Without a runtime the lease runs out on its own within the hour.
        let ports = self.ports;
        if let Ok(handle) = Handle::try_current() {
            drop(handle.spawn(async move { remove_both(&gateway, ports).await }));
        } else {
            warn!("port mapping dropped outside tokio; the router keeps it until the lease ends");
        }
    }
}

async fn add_both(
    gateway: &Gateway<Tokio>,
    local_ip: IpAddr,
    ports: Ports,
) -> Result<(), AddPortError> {
    add_one(
        gateway,
        PortMappingProtocol::UDP,
        SocketAddr::new(local_ip, ports.game),
    )
    .await?;
    add_one(
        gateway,
        PortMappingProtocol::TCP,
        SocketAddr::new(local_ip, ports.http),
    )
    .await
}

async fn add_one(
    gateway: &Gateway<Tokio>,
    protocol: PortMappingProtocol,
    local: SocketAddr,
) -> Result<(), AddPortError> {
    let port = local.port();
    match gateway
        .add_port(protocol, port, local, LEASE_SECS, DESCRIPTION)
        .await
    {
        Err(AddPortError::OnlyPermanentLeasesSupported) => {
            debug!(
                "router only takes permanent mappings, mapping {protocol} {port} without a lease"
            );
            gateway
                .add_port(protocol, port, local, 0, DESCRIPTION)
                .await
        }
        result => result,
    }
}

async fn remove_both(gateway: &Gateway<Tokio>, ports: Ports) {
    remove_one(gateway, PortMappingProtocol::UDP, ports.game).await;
    remove_one(gateway, PortMappingProtocol::TCP, ports.http).await;
}

async fn remove_one(gateway: &Gateway<Tokio>, protocol: PortMappingProtocol, port: u16) {
    if let Err(error) = gateway.remove_port(protocol, port).await {
        warn!("removing the {protocol} {port} mapping failed: {error}");
    }
}

async fn renew_forever(gateway: Gateway<Tokio>, local_ip: IpAddr, ports: Ports) {
    loop {
        sleep(RENEW_EVERY).await;
        if let Err(error) = add_both(&gateway, local_ip, ports).await {
            warn!("renewing the port mappings failed: {error}");
        }
    }
}
