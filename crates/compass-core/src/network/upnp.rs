//! Router port mapping over UPnP-IGD.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use igd_next::aio::Gateway;
use igd_next::aio::tokio::{Tokio, search_gateway};
use igd_next::{
    AddPortError, GetExternalIpError, PortMappingEntry, PortMappingProtocol, SearchError,
    SearchOptions,
};
use tokio::task::JoinHandle;
use tokio::time::sleep;
use tracing::{debug, warn};

use super::{Ports, lan};

const LEASE_SECS: u32 = 3600;
/// Half the lease, so one missed renewal still leaves time for the next.
const RENEW_EVERY: Duration = Duration::from_mins(30);
const RETRY_EVERY: Duration = Duration::from_mins(1);
/// Routers list their mappings by index with no count, so we stop looking here.
const MAX_LISTED_MAPPINGS: u32 = 128;
const DESCRIPTION: &str = "YS Compass Open Shen";

#[derive(Debug, thiserror::Error)]
pub enum UpnpError {
    #[error("no UPnP router answered: {0}")]
    Search(#[from] SearchError),
    #[error("the router didn't give its external address: {0}")]
    ExternalIp(#[from] GetExternalIpError),
    #[error("the router's external address {0} isn't public (carrier-grade NAT?); use a tunnel")]
    NotPublic(IpAddr),
    #[error("the router refused the mapping: {0}")]
    AddPort(#[from] AddPortError),
    #[error("finding this machine's address toward the router: {0}")]
    Io(#[from] io::Error),
}

/// UDP game and TCP HTTP mapped to this machine, renewed until `unmap`.
///
/// Dropping it without `unmap` leaves the mappings on the router until their lease ends.
#[derive(Debug)]
pub struct PortMapping {
    gateway: Option<Gateway<Tokio>>,
    local_ip: IpAddr,
    ports: Ports,
    external_ip: IpAddr,
    renew: JoinHandle<()>,
}

impl PortMapping {
    /// Finds the router and maps both ports to the same numbers outside.
    pub async fn map(ports: Ports) -> Result<Self, UpnpError> {
        let gateway = search_gateway(SearchOptions::default()).await?;
        let external_ip = gateway.get_external_ip().await?;
        if !lan::is_public(external_ip) {
            return Err(UpnpError::NotPublic(external_ip));
        }

        let local_ip = lan::local_ip_toward(gateway.addr)?;
        let game = SocketAddr::new(local_ip, ports.game);
        add_one(&gateway, PortMappingProtocol::UDP, game).await?;
        let http = SocketAddr::new(local_ip, ports.http);
        if let Err(error) = add_one(&gateway, PortMappingProtocol::TCP, http).await {
            remove_one(&gateway, PortMappingProtocol::UDP, game).await;
            return Err(error.into());
        }

        let renew = tokio::spawn(renew_forever(gateway.clone(), local_ip, ports));

        Ok(Self {
            gateway: Some(gateway),
            local_ip,
            ports,
            external_ip,
            renew,
        })
    }

    pub fn external_ip(&self) -> IpAddr {
        self.external_ip
    }

    /// Removes both mappings and waits for the router to answer.
    pub async fn unmap(mut self) {
        self.renew.abort();
        if let Some(gateway) = self.gateway.take() {
            remove_both(&gateway, self.local_ip, self.ports).await;
        }
    }
}

impl Drop for PortMapping {
    fn drop(&mut self) {
        self.renew.abort();
        if self.gateway.is_some() {
            warn!("port mapping dropped without unmap; the router keeps it until the lease ends");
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
            warn!("router only takes permanent mappings: {protocol} {port} stays until unmapped");
            gateway
                .add_port(protocol, port, local, 0, DESCRIPTION)
                .await
        }
        result => result,
    }
}

async fn remove_both(gateway: &Gateway<Tokio>, local_ip: IpAddr, ports: Ports) {
    let game = SocketAddr::new(local_ip, ports.game);
    remove_one(gateway, PortMappingProtocol::UDP, game).await;
    let http = SocketAddr::new(local_ip, ports.http);
    remove_one(gateway, PortMappingProtocol::TCP, http).await;
}

/// Removes the mapping of `local`'s port, only if it still points at `local`.
async fn remove_one(gateway: &Gateway<Tokio>, protocol: PortMappingProtocol, local: SocketAddr) {
    let port = local.port();
    match listed_mapping(gateway, protocol, port).await {
        Some(entry) if is_ours(&entry, local) => {
            if let Err(error) = gateway.remove_port(protocol, port).await {
                warn!("removing the {protocol} {port} mapping failed: {error}");
            }
        }
        Some(entry) => warn!(
            "leaving the {protocol} {port} mapping alone, it points at {}:{}",
            entry.internal_client, entry.internal_port
        ),
        None => warn!("the router lists no {protocol} {port} mapping, so we can't remove it"),
    }
}

async fn listed_mapping(
    gateway: &Gateway<Tokio>,
    protocol: PortMappingProtocol,
    port: u16,
) -> Option<PortMappingEntry> {
    for index in 0..MAX_LISTED_MAPPINGS {
        match gateway.get_generic_port_mapping_entry(index).await {
            Ok(entry) if entry.protocol == protocol && entry.external_port == port => {
                return Some(entry);
            }
            Ok(_) => {}
            // Past the last entry, or a router that doesn't list them.
            Err(error) => {
                debug!("listing port mappings stopped at {index}: {error}");
                return None;
            }
        }
    }

    None
}

fn is_ours(entry: &PortMappingEntry, local: SocketAddr) -> bool {
    entry.internal_port == local.port() && entry.internal_client.parse() == Ok(local.ip())
}

/// When to renew next: half the lease after a renewal, a minute after a failed one.
fn renew_after(renewal: &Result<(), AddPortError>) -> Duration {
    if renewal.is_ok() {
        RENEW_EVERY
    } else {
        RETRY_EVERY
    }
}

async fn renew_forever(gateway: Gateway<Tokio>, local_ip: IpAddr, ports: Ports) {
    let mut wait = RENEW_EVERY;
    loop {
        sleep(wait).await;
        let renewed = add_both(&gateway, local_ip, ports).await;
        if let Err(error) = &renewed {
            warn!("renewing the port mappings failed, retrying in {RETRY_EVERY:?}: {error}");
        }

        wait = renew_after(&renewed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(client: &str, internal_port: u16) -> PortMappingEntry {
        PortMappingEntry {
            remote_host: String::new(),
            external_port: 22102,
            protocol: PortMappingProtocol::UDP,
            internal_port,
            internal_client: client.to_owned(),
            enabled: true,
            port_mapping_description: DESCRIPTION.to_owned(),
            lease_duration: LEASE_SECS,
        }
    }

    #[test]
    fn only_a_mapping_to_this_machine_and_port_counts_as_ours() {
        let local: SocketAddr = "192.168.1.20:22102".parse().expect("valid address");
        assert!(is_ours(&entry("192.168.1.20", 22102), local), "ours");
        assert!(
            !is_ours(&entry("192.168.1.21", 22102), local),
            "another machine"
        );
        assert!(
            !is_ours(&entry("192.168.1.20", 22103), local),
            "another port"
        );
        assert!(!is_ours(&entry("desktop.lan", 22102), local), "a host name");
    }

    #[test]
    fn a_failed_renewal_retries_with_time_to_spare_before_the_lease_ends() {
        let lease = Duration::from_secs(LEASE_SECS.into());
        assert_eq!(renew_after(&Ok(())), RENEW_EVERY);
        assert!(
            RENEW_EVERY + renew_after(&Err(AddPortError::PortInUse)) * 10 < lease,
            "ten retries fit in the lease"
        );
    }
}
