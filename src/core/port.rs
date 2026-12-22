use std::net::{TcpListener, ToSocketAddrs};

/// Check if a port is available on localhost
pub fn is_port_available(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_ok()
}

/// Find an available port starting from the given port
pub fn find_available_port(start_port: u16) -> Option<u16> {
    (start_port..=u16::MAX)
        .take(100)
        .find(|&port| is_port_available(port))
}

/// Parse port from address string (e.g., "127.0.0.1:9090" -> 9090)
pub fn parse_port_from_addr(addr: &str) -> Option<u16> {
    addr.to_socket_addrs()
        .ok()?
        .next()
        .map(|socket_addr| socket_addr.port())
}
