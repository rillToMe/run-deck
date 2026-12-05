use std::{
    io,
    sync::{Mutex, PoisonError},
};

use socket2::{Domain, Protocol, Socket, Type};

#[cfg(windows)]
mod windows;

use crate::domain::{AdapterError, AdapterErrorKind, AdapterOperation, ListenPort, ServiceId};

static CLAIMED_PORTS: Mutex<Vec<ListenPort>> = Mutex::new(Vec::new());

pub(super) struct PortReservation {
    ports: Vec<ListenPort>,
    sockets: Vec<Socket>,
}

impl PortReservation {
    pub fn acquire(ports: &[ListenPort], id: &ServiceId) -> Result<Self, AdapterError> {
        #[cfg(windows)]
        let listeners = if ports.is_empty() {
            Vec::new()
        } else {
            windows::listening_ports().map_err(|cause| {
                AdapterError::new(
                    id.clone(),
                    AdapterOperation::Prepare,
                    AdapterErrorKind::Io,
                    format!("Could not inspect local TCP listeners: {cause}"),
                    true,
                )
            })?
        };
        let mut claimed = CLAIMED_PORTS.lock().unwrap_or_else(PoisonError::into_inner);
        let mut sockets = Vec::with_capacity(ports.len());
        for port in ports {
            #[cfg(windows)]
            if listeners.iter().any(|listener| port.overlaps(listener)) {
                return Err(port_error(
                    id,
                    port,
                    AdapterErrorKind::PortConflict,
                    "The configured TCP port overlaps an active local listener",
                ));
            }
            if claimed.iter().any(|other| port.overlaps(other)) {
                return Err(port_error(
                    id,
                    port,
                    AdapterErrorKind::PortConflict,
                    "The configured TCP port is claimed by another managed service",
                ));
            }
            let address = port.address();
            let socket = Socket::new(
                Domain::for_address(address),
                Type::STREAM,
                Some(Protocol::TCP),
            )
            .map_err(|cause| {
                port_error(
                    id,
                    port,
                    AdapterErrorKind::Io,
                    format!("Could not create a TCP port probe: {cause}"),
                )
            })?;
            socket.set_reuse_address(false).map_err(|cause| {
                port_error(
                    id,
                    port,
                    AdapterErrorKind::Io,
                    format!("Could not configure a TCP port probe: {cause}"),
                )
            })?;
            if address.is_ipv6() {
                socket.set_only_v6(false).map_err(|cause| {
                    port_error(
                        id,
                        port,
                        AdapterErrorKind::Io,
                        format!("Could not configure IPv6 port coverage: {cause}"),
                    )
                })?;
            }
            #[cfg(windows)]
            windows::require_exclusive_bind(&socket).map_err(|cause| {
                port_error(
                    id,
                    port,
                    AdapterErrorKind::Io,
                    format!("Could not configure exclusive TCP binding: {cause}"),
                )
            })?;
            socket.bind(&address.into()).map_err(|cause| {
                let kind = match cause.kind() {
                    io::ErrorKind::AddrInUse => AdapterErrorKind::PortConflict,
                    io::ErrorKind::PermissionDenied => AdapterErrorKind::PermissionDenied,
                    io::ErrorKind::AddrNotAvailable | io::ErrorKind::InvalidInput => {
                        AdapterErrorKind::InvalidConfiguration
                    }
                    _ => AdapterErrorKind::Io,
                };
                port_error(
                    id,
                    port,
                    kind,
                    format!("Could not bind the configured TCP port: {cause}"),
                )
            })?;
            sockets.push(socket);
        }
        claimed.extend_from_slice(ports);
        Ok(Self {
            ports: ports.to_vec(),
            sockets,
        })
    }

    pub fn release_sockets(&mut self) {
        self.sockets.clear();
    }
}

impl Drop for PortReservation {
    fn drop(&mut self) {
        let mut claimed = CLAIMED_PORTS.lock().unwrap_or_else(PoisonError::into_inner);
        claimed.retain(|port| !self.ports.contains(port));
    }
}

fn port_error(
    id: &ServiceId,
    port: &ListenPort,
    kind: AdapterErrorKind,
    message: impl Into<String>,
) -> AdapterError {
    AdapterError::new(id.clone(), AdapterOperation::Prepare, kind, message, true)
        .for_port(port.clone())
}

#[cfg(test)]
mod tests;
