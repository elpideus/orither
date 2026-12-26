//! The parts of `tools/testbed/link-lab.sh`: stand-ins for the relays and the address lookup
//! the link uses on the internet, and a device driven from the outside. The lab runs each in
//! a network namespace of its own, so the link meets real routers, firewalls and outages
//! without a packet leaving the computer.
//!
//! `lab root <dir>` writes a certificate for the internet's names, `lab relay <dir>` and
//! `lab names <dir>` serve them, and `lab device <data dir> <name> <phone|desktop>` takes one
//! command a line and says what happens as one JSON object a line.

use std::{
    collections::HashMap,
    env, fs,
    net::{IpAddr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use iroh_dns::{IROH_TXT_NAME, pkarr::SignedPacket};
use iroh_relay::server::{CertConfig, ClientRateLimit, QuicConfig, RelayConfig, Server, ServerConfig, TlsConfig};
use orither_link::{Device, DeviceKind, Event, Node, NodeConfig, PeerId};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use serde_json::{Value, json};
use simple_dns::{
    CLASS, Packet, PacketFlag, QTYPE, RCODE, ResourceRecord, TYPE,
    rdata::{A, AAAA, RData, TXT},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, copy_bidirectional, duplex, stdin},
    net::{TcpListener, UdpSocket, UnixListener, UnixStream},
    task::AbortHandle,
};
use tokio_rustls::TlsAcceptor;

/// What `iroh`'s defaults reach on the internet.
const NAMES: [&str; 5] = [
    "dns.iroh.link",
    "use1-1.relay.n0.iroh.link",
    "usw1-1.relay.n0.iroh.link",
    "euc1-1.relay.n0.iroh.link",
    "aps1-1.relay.n0.iroh.link",
];

const DAY: Duration = Duration::from_secs(86_400);

type Published = Arc<Mutex<HashMap<PeerId, SignedPacket>>>;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    let args: Vec<String> = env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["root", dir] => root(Path::new(dir)),
        ["relay", dir] => relay(Path::new(dir)).await,
        ["names", dir] => names(Path::new(dir)).await,
        ["device", dir, name, kind] => device(PathBuf::from(dir), name, kind).await,
        _ => bail!("usage: lab root|relay|names <dir>, or lab device <data dir> <name> <phone|desktop>"),
    }
}

fn root(dir: &Path) -> Result<()> {
    // Valid for as long as a real one, so that a wrong clock matters as it does outside.
    let now = SystemTime::now();
    let mut params = rcgen::CertificateParams::new(NAMES.map(str::to_owned))?;
    params.not_before = (now - 30 * DAY).into();
    params.not_after = (now + 60 * DAY).into();
    let key = rcgen::KeyPair::generate()?;
    fs::write(dir.join("root.der"), params.self_signed(&key)?.der())?;
    fs::write(dir.join("key.der"), key.serialize_der())?;
    Ok(())
}

fn tls(dir: &Path) -> Result<rustls::ServerConfig> {
    let cert = CertificateDer::from(fs::read(dir.join("root.der"))?);
    let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(fs::read(dir.join("key.der"))?));
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider).with_safe_default_protocol_versions()?;
    Ok(config.with_no_client_auth().with_single_cert(vec![cert], key)?)
}

fn everywhere(port: u16) -> SocketAddr {
    (Ipv6Addr::UNSPECIFIED, port).into()
}

async fn relay(dir: &Path) -> Result<()> {
    let mut relay = RelayConfig::new(everywhere(80));
    relay.tls = Some(TlsConfig::new(everywhere(443), CertConfig::Manual { server_config: tls(dir)? }));
    // How many bytes a second each connection may send, as iroh's public relays have a limit.
    if let Ok(limit) = env::var("LAB_RELAY_LIMIT") {
        relay.limits.client_rx = Some(ClientRateLimit::new(limit.parse()?));
    }
    let mut config = ServerConfig::default();
    config.relay = Some(relay);
    config.quic = Some(QuicConfig::new(everywhere(iroh_relay::defaults::DEFAULT_RELAY_QUIC_PORT)));
    let _server = Server::spawn(config).await?;
    println!("relay up");
    std::future::pending().await
}

/// The DNS server for the whole lab, and the web service devices publish their addresses to.
/// `<dir>/hosts` holds `<name> <address>` lines. While `<dir>/lookup-refuses` exists, every
/// request is told to come back later.
async fn names(dir: &Path) -> Result<()> {
    let hosts = fs::read_to_string(dir.join("hosts"))?;
    let hosts: Vec<(String, IpAddr)> = hosts
        .lines()
        .filter_map(|line| line.split_once(' '))
        .map(|(name, address)| Ok((name.to_owned(), address.parse()?)))
        .collect::<Result<_>>()?;
    let published = Published::default();
    let socket = UdpSocket::bind(everywhere(53)).await?;
    let web = TcpListener::bind(everywhere(443)).await?;
    println!("names up");
    let acceptor = TlsAcceptor::from(Arc::new(tls(dir)?));
    let (records, refuses) = (published.clone(), dir.join("lookup-refuses"));
    tokio::spawn(async move {
        while let Ok((stream, _)) = web.accept().await {
            let (acceptor, records, refuses) = (acceptor.clone(), records.clone(), refuses.clone());
            tokio::spawn(async move {
                let stream = acceptor.accept(stream).await?;
                lookup_requests(stream, records, refuses).await
            });
        }
    });
    let mut buffer = [0; 1500];
    loop {
        let (size, from) = socket.recv_from(&mut buffer).await?;
        if let Ok(reply) = answer(&buffer[..size], &hosts, &published) {
            let _ = socket.send_to(&reply, from).await;
        }
    }
}

fn answer(query: &[u8], hosts: &[(String, IpAddr)], published: &Published) -> Result<Vec<u8>> {
    let query = Packet::parse(query)?;
    let mut reply = Packet::new_reply(query.id());
    reply.set_flags(PacketFlag::RECURSION_DESIRED | PacketFlag::RECURSION_AVAILABLE);
    let question = query.questions.first().context("no question")?;
    reply.questions.push(question.clone());
    let asked = question.qname.to_string().to_ascii_lowercase();
    let add = |data: RData<'static>| ResourceRecord::new(question.qname.clone(), CLASS::IN, 30, data);
    let mut known = false;
    for (_, address) in hosts.iter().filter(|(name, _)| *name == asked) {
        known = true;
        match (address, question.qtype) {
            (IpAddr::V4(ip), QTYPE::TYPE(TYPE::A)) => reply.answers.push(add(RData::A(A::from(*ip)))),
            (IpAddr::V6(ip), QTYPE::TYPE(TYPE::AAAA)) => reply.answers.push(add(RData::AAAA(AAAA::from(*ip)))),
            _ => {}
        }
    }
    let mut labels = asked.split('.');
    if labels.next() == Some(IROH_TXT_NAME)
        && let Some(id) = labels.next().and_then(|label| PeerId::from_z32(label).ok())
        && let Some(packet) = published.lock().unwrap().get(&id)
    {
        known = true;
        for text in packet.txt_records(IROH_TXT_NAME) {
            reply.answers.push(add(RData::TXT(TXT::new().with_string(&text)?.into_owned())));
        }
    }
    if !known {
        *reply.rcode_mut() = RCODE::NameError;
    }
    Ok(reply.build_bytes_vec()?)
}

/// `PUT` and `GET /pkarr/<id>`, as `dns.iroh.link` serves them.
async fn lookup_requests(
    stream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    published: Published,
    refuses: PathBuf,
) -> Result<()> {
    let mut stream = BufReader::new(stream);
    loop {
        let (mut request, mut length) = (String::new(), 0);
        if stream.read_line(&mut request).await? == 0 {
            return Ok(());
        }
        loop {
            let mut header = String::new();
            stream.read_line(&mut header).await?;
            let header = header.trim().to_ascii_lowercase();
            if header.is_empty() {
                break;
            }
            if let Some(value) = header.strip_prefix("content-length:") {
                length = value.trim().parse()?;
            }
        }
        let mut body = vec![0; length];
        stream.read_exact(&mut body).await?;
        let (method, path) = request.split_once(' ').context("no method")?;
        let id = path.trim_start_matches("/pkarr/").split(' ').next().unwrap_or_default();
        let (status, answer) = match PeerId::from_z32(id) {
            _ if refuses.exists() => ("429 Too Many Requests", Vec::new()),
            Err(_) => ("400 Bad Request", Vec::new()),
            Ok(id) if method == "PUT" => match SignedPacket::from_relay_payload(&id, &body) {
                Ok(packet) => {
                    published.lock().unwrap().insert(id, packet);
                    ("204 No Content", Vec::new())
                }
                Err(_) => ("400 Bad Request", Vec::new()),
            },
            Ok(id) => match published.lock().unwrap().get(&id) {
                Some(packet) => ("200 OK", packet.to_relay_payload()),
                None => ("404 Not Found", Vec::new()),
            },
        };
        let head = format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\n\r\n", answer.len());
        stream.write_all(head.as_bytes()).await?;
        stream.write_all(&answer).await?;
        stream.flush().await?;
    }
}

/// Says what happened, and when: every device of a lab reads the same clock.
fn say(event: &str, more: Value) {
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |now| now.as_millis());
    let mut line = json!({ "event": event, "at": at as u64 });
    if let (Value::Object(line), Value::Object(more)) = (&mut line, more) {
        line.extend(more);
    }
    println!("{line}");
}

async fn device(data_dir: PathBuf, name: &str, kind: &str) -> Result<()> {
    let kind = if kind == "phone" { DeviceKind::Phone } else { DeviceKind::Desktop };
    let device = Device { name: name.to_owned(), kind };
    let (node, mut events) = Node::start(NodeConfig { data_dir, device, offline: false }).await?;
    say("started", json!({ "id": node.id().to_string() }));

    tokio::spawn(async move {
        while let Some(event) = events.recv().await {
            match event {
                Event::Paired(peer) => say("paired", json!({ "peer": peer.device.name })),
                Event::Unpaired(_) => say("unpaired", json!({})),
                Event::Connected(peer) => say("connected", json!({ "peer": peer.device.name })),
                Event::Disconnected(_) => say("disconnected", json!({})),
                Event::Route { route, .. } => say("route", json!({ "route": route })),
                Event::Call(call) => call.responder.ok(call.body),
                Event::Stream(mut incoming) => {
                    tokio::spawn(async move { tokio::io::copy(&mut incoming.stream.recv, &mut tokio::io::sink()).await });
                }
                _ => {}
            }
        }
    });

    let mut lines = BufReader::new(stdin()).lines();
    let (mut linking, mut cable) = (None, None::<AbortHandle>);
    while let Some(line) = lines.next_line().await? {
        let (command, argument) = line.split_once(' ').unwrap_or((&line, ""));
        match command {
            // A cable is a socket in the file system, which leads from any network to any other.
            "cable" => {
                let stream = if node.device().kind == DeviceKind::Desktop {
                    let _ = fs::remove_file(argument);
                    let listener = UnixListener::bind(argument)?;
                    say("waiting", json!({}));
                    listener.accept().await?.0
                } else {
                    UnixStream::connect(argument).await?
                };
                let (mut near, far) = duplex(1 << 16);
                let mut stream = stream;
                let copying = tokio::spawn(async move { copy_bidirectional(&mut stream, &mut near).await });
                cable = Some(copying.abort_handle());
                say("cable", json!({ "to": node.add_cable(far).await?.to_string() }));
            }
            "unplug" => {
                if let Some(cable) = cable.take() {
                    cable.abort();
                }
            }
            "key" => {
                let key = linking.get_or_insert_with(|| node.start_linking()).key(&argument.parse()?)?;
                say("key", json!({ "key": key }));
            }
            "linking" => {
                linking.get_or_insert_with(|| node.start_linking());
            }
            "join" => {
                let (node, key) = (node.clone(), argument.to_owned());
                tokio::spawn(async move {
                    match node.join(&key).await {
                        Ok(peer) => say("joined", json!({ "peer": peer.device.name })),
                        Err(err) => say("refused", json!({ "why": format!("{err:#}") })),
                    }
                });
            }
            "network" => node.network_changed().await,
            "diagnose" => {
                let (node, peer) = (node.clone(), argument.parse()?);
                tokio::spawn(async move { say("diagnosis", json!(node.diagnose(&peer).await)) });
            }
            "ping" => match node.any_session() {
                Some(session) => {
                    let asked = Instant::now();
                    let answer = session.call("lab", "ping", json!({}));
                    match tokio::time::timeout(Duration::from_secs(5), answer).await {
                        Ok(Ok(_)) => say("pong", json!({ "ms": asked.elapsed().as_secs_f64() * 1e3, "route": session.route() })),
                        _ => say("silence", json!({})),
                    }
                }
                None => say("offline", json!({})),
            },
            // Keeps the link as full as a file does, until the stream breaks.
            "send" => {
                let session = node.any_session().context("no session")?;
                let mut stream = session.open("lab", "send", json!({})).await?;
                tokio::spawn(async move {
                    while stream.send.write_all(&[0; 16 * 1024]).await.is_ok() {}
                    say("cut", json!({}));
                });
                say("sending", json!({}));
            }
            "stop" => break,
            _ => bail!("unknown command {command}"),
        }
    }
    node.shutdown().await;
    Ok(())
}
