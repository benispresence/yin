//! Asks the router at home to let other nodes in, over UPnP, as the programs of
//! Ethereum and IPFS do. Without that, only this node can call others, and what
//! only it has, such as the image of a new token, may reach nobody.
//!
//! It opens one port, the one for nodes, towards this computer. The router closes
//! it again within an hour after the node has stopped.

use crate::node::Node;
use crate::p2p::is_public;
use crate::term;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream, UdpSocket};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// For how many seconds the port stays open, unless the node asks again
const LEASE: u64 = 3600;
/// How long to wait after the router has said no, or if there is none
const PAUSE: u64 = 900;
/// The most that is read from a router
const LARGEST: usize = 256 << 10;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Door {
    /// The node doesn't ask, or has not asked yet.
    Unknown,
    Open,
    Shut,
}

/// The part of a router that opens ports: where it is, and of which kind.
#[derive(PartialEq, Debug)]
struct Service {
    at: SocketAddrV4,
    path: String,
    kind: String,
}

/// This computer's address in the network at home. None if it is on the internet
/// itself, or not connected. Nothing is sent for that.
fn own_address() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(a) if !a.is_loopback() && !a.is_unspecified() && !is_public(&IpAddr::V4(a)) => Some(a),
        _ => None,
    }
}

/// Reads http://HOST:PORT/PATH. The host has to be the router that said so, so
/// that nobody can send this node elsewhere.
fn place(url: &str, router: Ipv4Addr) -> Option<(SocketAddrV4, String)> {
    let rest = url.trim().strip_prefix("http://")?;
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let (ip, port) = host.split_once(':').unwrap_or((host, "80"));
    let at = SocketAddrV4::new(ip.parse().ok()?, port.parse().ok()?);
    let is_fine = *at.ip() == router && path.bytes().all(|b| b.is_ascii_graphic());
    if is_fine { Some((at, String::from(if path.is_empty() { "/" } else { path }))) } else { None }
}

/// The value of a line of a header such as "Location: ..."
fn header<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.lines().filter_map(|l| l.split_once(':')).find(|(n, _)| n.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim())
}

/// What is between <name> and </name>
fn inside<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let (open, close) = (format!("<{}>", name), format!("</{}>", name));
    let rest = &xml[xml.find(&open)? + open.len()..];
    Some(rest[..rest.find(&close)?].trim())
}

/// Asks everybody in the network at home which of them is a router.
fn look(own: Ipv4Addr) -> Vec<(SocketAddrV4, String)> {
    let mut found = Vec::new();
    let socket = match UdpSocket::bind((own, 0)) {
        Ok(s) => s,
        Err(_) => return found,
    };
    let _ = socket.set_read_timeout(Some(Duration::from_millis(500)));
    // Every router listens there that can do this.
    let group = (Ipv4Addr::new(239, 255, 255, 250), 1900);
    let start = Instant::now();
    let mut asked = 0;
    while start.elapsed() < Duration::from_secs(4) {
        // Twice, as such a message can get lost.
        if asked < 2 && start.elapsed() >= Duration::from_secs(asked) {
            asked += 1;
            for version in [1, 2] {
                let ask = format!(
                    "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\n\
                     ST: urn:schemas-upnp-org:device:InternetGatewayDevice:{}\r\n\r\n",
                    version
                );
                let _ = socket.send_to(ask.as_bytes(), group);
            }
        }
        let mut data = [0; 2048];
        if let Ok((n, SocketAddr::V4(from))) = socket.recv_from(&mut data) {
            let text = String::from_utf8_lossy(&data[..n]).into_owned();
            let at = header(&text, "location").and_then(|l| place(l, *from.ip()));
            found.extend(at.filter(|p| !is_public(&IpAddr::V4(*from.ip())) && !found.contains(p)));
        }
        if !found.is_empty() && start.elapsed() > Duration::from_secs(2) {
            break;
        }
    }
    found.truncate(4);
    found
}

/// Puts the pieces together in which some routers send their answers.
fn joined(mut body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(end) = body.windows(2).position(|w| w == b"\r\n") {
        let line = String::from_utf8_lossy(&body[..end]).into_owned();
        let size = usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16).unwrap_or(0);
        let rest = &body[end + 2..];
        if size == 0 || size > rest.len() {
            break;
        }
        out.extend_from_slice(&rest[..size]);
        body = rest.get(size + 2..).unwrap_or(&[]);
    }
    out
}

/// Sends a request, and returns the number of the answer and its text.
fn talk(at: SocketAddrV4, request: &str) -> Option<(u16, String)> {
    let mut stream = TcpStream::connect_timeout(&SocketAddr::V4(at), Duration::from_secs(3)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    stream.set_write_timeout(Some(Duration::from_secs(3))).ok()?;
    stream.write_all(request.as_bytes()).ok()?;
    let start = Instant::now();
    let (mut data, mut part) = (Vec::new(), [0; 4096]);
    while data.len() < LARGEST && start.elapsed() < Duration::from_secs(10) {
        let n = match stream.read(&mut part) {
            Ok(n) if n > 0 => n,
            _ => break,
        };
        data.extend_from_slice(&part[..n]);
        // Some keep the connection open, though they are asked not to.
        if let Some(h) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&data[..h]).into_owned();
            let size = header(&head, "content-length").and_then(|l| l.parse::<usize>().ok());
            if size.is_some_and(|s| data.len() - h - 4 >= s) {
                break;
            }
        }
    }
    let end = data.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&data[..end]).into_owned();
    let status = head.split(' ').nth(1)?.parse().ok()?;
    let in_pieces = header(&head, "transfer-encoding").is_some_and(|t| t.eq_ignore_ascii_case("chunked"));
    let body = if in_pieces { joined(&data[end + 4..]) } else { data[end + 4..].to_vec() };
    Some((status, String::from_utf8_lossy(&body).into_owned()))
}

/// Reads in a router's description of itself what can open ports.
fn services(xml: &str, router: SocketAddrV4) -> Vec<Service> {
    let mut out = Vec::new();
    for part in xml.split("<service>").skip(1) {
        let (kind, url) = match (inside(part, "serviceType"), inside(part, "controlURL")) {
            (Some(k), Some(u)) => (k, u),
            _ => continue,
        };
        let name = kind.strip_prefix("urn:schemas-upnp-org:service:").unwrap_or("");
        let is_right = matches!(name, "WANIPConnection:1" | "WANIPConnection:2" | "WANPPPConnection:1");
        let url = if url.starts_with("http://") {
            String::from(url)
        } else {
            format!("http://{}/{}", router, url.trim_start_matches('/'))
        };
        if let Some((at, path)) = place(&url, *router.ip()).filter(|_| is_right) {
            out.push(Service { at, path, kind: String::from(kind) });
        }
    }
    out
}

/// Asks for the port. The error says what the router answered.
fn open(s: &Service, own: Ipv4Addr, port: u16) -> Result<(), String> {
    let body = format!(
        "<?xml version=\"1.0\"?>\r\n<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:AddPortMapping xmlns:u=\"{}\">\
         <NewRemoteHost></NewRemoteHost><NewExternalPort>{}</NewExternalPort><NewProtocol>TCP</NewProtocol>\
         <NewInternalPort>{}</NewInternalPort><NewInternalClient>{}</NewInternalClient><NewEnabled>1</NewEnabled>\
         <NewPortMappingDescription>Yin</NewPortMappingDescription><NewLeaseDuration>{}</NewLeaseDuration>\
         </u:AddPortMapping></s:Body></s:Envelope>\r\n",
        s.kind, port, port, own, LEASE
    );
    let request = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nContent-Length: {}\r\n\
         SOAPAction: \"{}#AddPortMapping\"\r\nConnection: close\r\n\r\n{}",
        s.path, s.at, body.len(), s.kind, body
    );
    match talk(s.at, &request) {
        Some((200, _)) => Ok(()),
        Some((_, text)) => {
            let code = inside(&text, "errorCode").and_then(|c| c.parse::<u16>().ok());
            Err(match code {
                Some(718) => String::from("another computer at home has this port"),
                Some(725) => String::from("the router would leave the port open for ever"),
                Some(c) => format!("the router said no, with error {}", c),
                None => String::from("the router said no"),
            })
        }
        None => Err(String::from("the router did not answer")),
    }
}

/// Finds the router and asks it.
fn ask(own: Ipv4Addr, port: u16) -> Result<(), String> {
    let mut why = String::from("no router here opens ports by itself");
    for (at, path) in look(own) {
        let request = format!("GET {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n", path, at);
        let text = match talk(at, &request) {
            Some((200, t)) => t,
            _ => continue,
        };
        for s in services(&text, at) {
            match open(&s, own, port) {
                Ok(()) => return Ok(()),
                Err(e) => why = e,
            }
        }
    }
    Err(why)
}

/// Keeps the port open while the node runs.
pub fn keep(node: Arc<Node>) {
    loop {
        let done = own_address().map(|own| ask(own, node.p2p_port));
        let door = match &done {
            Some(Ok(())) => Door::Open,
            Some(Err(_)) => Door::Shut,
            None => Door::Unknown,
        };
        let before = std::mem::replace(&mut *node.door.lock().unwrap(), door);
        if door != before {
            match done {
                Some(Ok(())) => term::event(&format!("the router lets other nodes in at port {}", node.p2p_port)),
                Some(Err(why)) => term::event(&format!("other nodes can't call this one: {}", why)),
                None => {}
            }
        }
        std::thread::sleep(Duration::from_secs(if door == Door::Open { LEASE / 2 } else { PAUSE }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    const HERE: Ipv4Addr = Ipv4Addr::LOCALHOST;

    fn description(url: &str) -> String {
        format!(
            "<?xml version=\"1.0\"?><root><device><serviceList><service><serviceType>urn:schemas-upnp-org:service:\
             Layer3Forwarding:1</serviceType><controlURL>/no</controlURL></service></serviceList><deviceList><device>\
             <serviceList><service>\n <serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType>\n \
             <controlURL>{}</controlURL></service></serviceList></device></deviceList></device></root>",
            url
        )
    }

    /// A router that gives one answer. Returns where it is, and what it was asked.
    fn router(answer: String) -> (SocketAddrV4, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind((HERE, 0)).unwrap();
        let at = SocketAddrV4::new(HERE, l.local_addr().unwrap().port());
        let heard = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let (mut all, mut part) = (Vec::new(), [0; 4096]);
            loop {
                let n = s.read(&mut part).unwrap();
                all.extend_from_slice(&part[..n]);
                let text = String::from_utf8_lossy(&all).into_owned();
                if n == 0 || text.ends_with("\r\n\r\n") || text.ends_with("</s:Envelope>\r\n") {
                    s.write_all(answer.as_bytes()).unwrap();
                    return text;
                }
            }
        });
        (at, heard)
    }

    #[test]
    fn a_router_opens_the_port() {
        let at = SocketAddrV4::new(HERE, 5000);
        let kind = "urn:schemas-upnp-org:service:WANIPConnection:1";
        for (url, path, port) in [("/ctl/IPConn", "/ctl/IPConn", 5000), ("ctl", "/ctl", 5000), ("http://127.0.0.1:81/x", "/x", 81)] {
            let s = Service { at: SocketAddrV4::new(HERE, port), path: String::from(path), kind: String::from(kind) };
            assert_eq!(services(&description(url), at), vec![s]);
        }
        let (at, heard) = router(String::from("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok"));
        let s = Service { at, path: String::from("/ctl"), kind: String::from(kind) };
        assert_eq!(open(&s, Ipv4Addr::new(192, 168, 1, 7), 30946), Ok(()));
        let asked = heard.join().unwrap();
        assert!(asked.starts_with("POST /ctl HTTP/1.1\r\n"));
        assert_eq!(header(&asked, "soapaction"), Some("\"urn:schemas-upnp-org:service:WANIPConnection:1#AddPortMapping\""));
        let (_, body) = asked.split_once("\r\n\r\n").unwrap();
        assert_eq!(header(&asked, "content-length").unwrap(), format!("{}", body.len()));
        for (name, value) in [("NewExternalPort", "30946"), ("NewInternalPort", "30946"), ("NewInternalClient", "192.168.1.7")] {
            assert_eq!(inside(body, name), Some(value));
        }
    }

    #[test]
    fn a_router_can_say_no() {
        for (code, why) in [("718", "another computer"), ("725", "for ever"), ("606", "error 606"), ("x", "said no")] {
            let body = format!("<s:Envelope><errorCode>{}</errorCode></s:Envelope>", code);
            // In two pieces
            let (a, b) = body.split_at(20);
            let (at, _) = router(format!(
                "HTTP/1.1 500 No\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{}\r\n{:x}\r\n{}\r\n0\r\n\r\n",
                a.len(), a, b.len(), b
            ));
            let s = Service { at, path: String::from("/"), kind: String::from("k") };
            let said = open(&s, HERE, 1).unwrap_err();
            assert!(said.contains(why), "{}", said);
        }
    }

    #[test]
    fn nobody_can_send_the_node_elsewhere() {
        let router = Ipv4Addr::new(192, 168, 1, 1);
        let fine = (SocketAddrV4::new(router, 80), String::from("/"));
        assert_eq!(place("http://192.168.1.1", router), Some(fine));
        for url in ["http://192.168.1.2/", "http://example.org/", "https://192.168.1.1/", "http://192.168.1.1/a b", "http://192.168.1.1:x/", ""] {
            assert_eq!(place(url, router), None, "{}", url);
        }
        let at = SocketAddrV4::new(router, 80);
        assert!(services(&description("http://8.8.8.8/ctl"), at).is_empty());
        for junk in ["", "<service>", "<service><serviceType></serviceType>", "</service><service></controlURL><controlURL>"] {
            assert!(services(junk, at).is_empty());
        }
        for (pieces, text) in [("5\r\nhello\r\n0\r\n\r\n", "hello"), ("ffffffffffffffff\r\nx", ""), ("9\r\nshort", ""), ("", "")] {
            assert_eq!(joined(pieces.as_bytes()), text.as_bytes());
        }
    }
}
