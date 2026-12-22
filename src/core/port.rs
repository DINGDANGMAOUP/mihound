use std::net::TcpListener;

/// Check if a port is available on localhost
fn is_port_available(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_ok()
}

/// Find an available port starting from the given port
pub fn find_available_port(start_port: u16) -> Option<u16> {
    (start_port..=u16::MAX)
        .take(100)
        .find(|&port| is_port_available(port))
}
