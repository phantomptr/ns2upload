//! `ns2upload`: a page in the browser for everything NS2Upload does, automatic backups while it runs, and MCP
//! at /mcp. Only this computer can open it, unless it is started with --lan; then a key is needed.
mod app;
mod guard;
mod mcp;
#[cfg(test)]
mod tests;
mod web;

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::PathBuf;

use app::App;
use ns2_core::Res;

const PORT: u16 = 19410;
const USAGE: &str = "usage: ns2upload [--state <folder>] [--port <number>] [--lan] [--no-open]

Opens NS2Upload's page in your browser. It backs up the console by itself each time NS2Upload is opened there.

  --lan       other devices in your network, like a phone, can open it too, with the link it prints
  --no-open   does not open the browser
  --state     where the settings and this computer's key are (~/.ns2upload)";

/// This computer's address in the home network. Nothing is sent: connecting a UDP socket only picks a route.
fn lan_address() -> Option<IpAddr> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect((Ipv4Addr::new(192, 168, 1, 1), 9)).ok()?;
    s.local_addr().ok().map(|a| a.ip()).filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
}

async fn run() -> Res<()> {
    let mut args = std::env::args().skip(1);
    let (mut state, mut port, mut lan, mut open) = (None, PORT, false, true);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--state" => state = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            "--port" => port = args.next().and_then(|p| p.parse().ok()).ok_or(USAGE)?,
            "--lan" => lan = true,
            "--no-open" => open = false,
            _ => return Err(USAGE.into()),
        }
    }
    let state = match state {
        Some(s) => s,
        None => PathBuf::from(std::env::home_dir().ok_or("no home folder: use --state")?).join(".ns2upload"),
    };
    let app = App::new(state, lan)?;
    let ip = if lan { Ipv4Addr::UNSPECIFIED } else { Ipv4Addr::LOCALHOST };
    let listener = tokio::net::TcpListener::bind(SocketAddr::from((ip, port)))
        .await
        .map_err(|e| format!("port {port}: {e}. Is NS2Upload running already? Else choose another with --port"))?;
    let key = app.key.as_ref().map(|k| format!("?key={k}")).unwrap_or_default();
    let here = format!("http://localhost:{port}/{key}");
    println!("NS2Upload: {here}");
    if lan {
        let host = std::env::var("NS2UPLOAD_HOST").ok().or_else(|| lan_address().map(|ip| ip.to_string()));
        if let Some(host) = host {
            let link = format!("http://{host}:{port}/{key}");
            println!("On your phone: {link}\nAnyone with this link can use it. Do not share it.");
            let _ = app.phone.set(link);
        }
    }
    if open {
        let _ = open::that_detached(&here);
    }
    tokio::spawn(app::watch(app.clone()));
    tokio::select! {
        r = axum::serve(listener, web::router(app)) => Ok(r?),
        _ = tokio::signal::ctrl_c() => Ok(()),
    }
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
