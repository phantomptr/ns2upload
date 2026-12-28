//! Finds consoles in the home network: asks every address of it on the helper's port. AVA1's server says its key
//! and name first, and whoever asked hangs up before saying anything about itself. So the console shows no code,
//! and a computer that is connected stays connected.
use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::Arc;
use std::time::Duration;

use ava1::conn::{FrameReader, FrameWriter};
use ava1::gen::{HelloInfo, Hs1, Hs2, ServerInfo, PROTOCOL_VERSION};
use ava1::keys::{Handshake, Identity};
use ava1::wire::Message;
use tokio::net::TcpStream;

use crate::client::PORT;
use crate::Res;

/// The name the helper gives itself (helper/source/node.c). Others may speak AVA1 too.
const NAME: &str = "Switch 2";
/// Long enough for a second try when the first packet is lost.
const CONNECT: Duration = Duration::from_millis(1500);
const ANSWER: Duration = Duration::from_secs(3);
/// At once. macOS lets a program have 256 files and connections.
const AT_ONCE: usize = 128;

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub at: SocketAddrV4,
    pub key: [u8; 32],
}
impl Found {
    /// As a person would type it.
    pub fn address(&self) -> String {
        if self.at.port() == PORT { self.at.ip().to_string() } else { self.at.to_string() }
    }
}

/// The addresses next to `ip`: its network, but at most the 254 that differ in the last number.
fn next_to(ip: Ipv4Addr, prefix: u8) -> impl Iterator<Item = Ipv4Addr> {
    let own = u32::from(ip);
    let mask = u32::MAX.checked_shl(32 - u32::from(prefix.clamp(24, 32))).unwrap_or(0);
    let (first, last) = (own & mask, own | !mask);
    (first..=last).filter(move |&a| a != own && a != first && a != last).map(Ipv4Addr::from)
}

/// Where a console can be: in the networks this computer is in, and in the one of `last`, where it was before (from
/// inside a container that is another one). Only home networks, never the internet.
pub fn places(last: Option<Ipv4Addr>) -> Vec<SocketAddrV4> {
    let mut all = BTreeSet::new();
    for i in if_addrs::get_if_addrs().unwrap_or_default() {
        // Networks between this computer and its own containers and virtual machines.
        let own = ["docker", "br-", "veth", "virbr"].iter().any(|n| i.name.starts_with(n));
        if let (if_addrs::IfAddr::V4(a), false) = (i.addr, own) {
            if a.ip.is_private() {
                all.extend(next_to(a.ip, a.prefixlen));
            }
        }
    }
    if let Some(ip) = last.filter(Ipv4Addr::is_private) {
        all.extend(next_to(ip, 24));
        all.insert(ip);
    }
    all.into_iter().map(|ip| SocketAddrV4::new(ip, PORT)).collect()
}

/// The key of the helper that answers there, if one does.
async fn ask(at: SocketAddrV4, me: &Identity) -> Option<[u8; 32]> {
    let s = tokio::time::timeout(CONNECT, TcpStream::connect(at)).await.ok()?.ok()?;
    let talk = async {
        let (r, w) = s.into_split();
        let (mut r, mut w) = (FrameReader::new(r), FrameWriter::new(w));
        let mut hs = Handshake::initiator(me).ok()?;
        let hello = HelloInfo { version_min: PROTOCOL_VERSION, version_max: PROTOCOL_VERSION, caps: 0 }.to_bytes().ok()?;
        w.send_msg(0, &Hs1 { noise: hs.write(&hello).ok()? }).await.ok()?;
        let answer: Hs2 = r.recv().await.ok()?.decode().ok()?;
        let info = ServerInfo::decode(&hs.read(&answer.noise).ok()?).ok()?;
        (info.name.as_deref() == Some(NAME)).then(|| hs.remote_static())?
    };
    tokio::time::timeout(ANSWER, talk).await.ok()?
}

/// The consoles at these places. One that answers at two addresses is there twice.
pub async fn look(places: Vec<SocketAddrV4>) -> Res<Vec<Found>> {
    // A key of its own, though it is not even sent.
    let me = Arc::new(Identity::generate()?);
    let room = Arc::new(tokio::sync::Semaphore::new(AT_ONCE));
    let mut asked = tokio::task::JoinSet::new(); // whoever stops waiting stops all of them
    for at in places {
        let (me, room) = (me.clone(), room.clone());
        asked.spawn(async move {
            let _one = room.acquire_owned().await.ok()?;
            ask(at, &me).await.map(|key| Found { at, key })
        });
    }
    let mut found = vec![];
    while let Some(f) = asked.join_next().await {
        found.extend(f.ok().flatten());
    }
    found.sort_by_key(|f| f.at);
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::Pairing;
    use crate::stand_in::Bench;

    #[test]
    fn asks_only_next_door() {
        let of = |ip: &str, prefix| next_to(ip.parse().unwrap(), prefix).map(|a| a.to_string()).collect::<Vec<_>>();
        let home = of("192.168.1.20", 24);
        assert_eq!((home.len(), &*home[0], &*home[252]), (253, "192.168.1.1", "192.168.1.254"));
        assert!(!home.contains(&"192.168.1.20".to_string()), "not itself");
        assert_eq!(of("10.1.2.3", 8), of("10.1.2.3", 24), "not all 16 million");
        assert_eq!(of("192.168.1.5", 30), ["192.168.1.6"]);
        assert!(of("192.168.1.5", 32).is_empty());
        // 192.0.2.0/24 is nobody's private network.
        let is_next = |ip: &str| places(Some(ip.parse().unwrap())).iter().any(|p| p.ip().octets()[..3] == ip.parse::<Ipv4Addr>().unwrap().octets()[..3]);
        assert!(is_next("10.99.98.7") && !is_next("192.0.2.7"));
        assert!(places(None).iter().all(|p| p.ip().is_private() && p.port() == PORT));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn finds_a_console_and_leaves_it_alone() {
        let b = Bench::new("find").await;
        let at: SocketAddrV4 = b.client.addr.parse().unwrap();
        // Others that must not be taken for it: silent, talking about something else, not there.
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let other = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let v4 = |a: std::net::SocketAddr| a.to_string().parse::<SocketAddrV4>().unwrap();
        let places = vec![v4(silent.local_addr().unwrap()), v4(other.local_addr().unwrap()), "127.0.0.1:1".parse().unwrap(), at];
        tokio::spawn(async move {
            while let Ok((mut s, _)) = other.accept().await {
                let _ = tokio::io::AsyncWriteExt::write_all(&mut s, b"HTTP/1.1 400 Bad Request\r\n\r\n").await;
            }
        });

        let Pairing::Known(working) = b.client.pair().await.unwrap() else { panic!("they know each other") };
        let found = look(places).await.unwrap();
        assert_eq!(found, [Found { at, key: working.peer_key() }]);
        assert_eq!(found[0].address(), at.to_string());
        assert_eq!(Found { at: SocketAddrV4::new([192, 168, 1, 20].into(), PORT), key: [0; 32] }.address(), "192.168.1.20");
        assert_eq!(b.client.info(&working).await.unwrap().name, "Switch 2", "whoever was connected still is");
    }
}
