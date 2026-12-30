//! `ns2upload`: a page in the browser for everything NS2Upload does, automatic backups while it runs, and MCP
//! at /mcp. Only this computer can open it, unless it is started with --lan; then a key is needed.
mod app;
mod autostart;
mod guard;
mod mcp;
#[cfg(test)]
mod tests;
mod update;
mod web;
mod zip;

use std::io::{ErrorKind, IsTerminal, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::time::Duration;

use app::App;
use ns2_core::Res;

const PORT: u16 = 19410;
const USAGE: &str = "usage: ns2upload [--state <folder>] [--port <number>] [--lan] [--no-open] [--background]

Opens NS2Upload's page in your browser. It backs up the console by itself each time NS2Upload is opened there.

  --lan         other devices in your network, like a phone, can open it too, with the link it prints
  --no-open     does not open the browser
  --background  as it starts with the computer: no browser and no window. Quit in the page's settings ends it
  --state       where the settings and this computer's key are (~/.ns2upload)
  --version     says which version this is, and nothing else";

/// This computer's address in the home network. Nothing is sent: connecting a UDP socket only picks a route.
fn lan_address() -> Option<IpAddr> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect((Ipv4Addr::new(192, 168, 1, 1), 9)).ok()?;
    s.local_addr().ok().map(|a| a.ip()).filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
}

/// NS2Upload already answers there. Its page and its refusals all have its name in them.
fn running(port: u16) -> bool {
    let ask = || {
        let mut s = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), Duration::from_secs(1))?;
        s.set_read_timeout(Some(Duration::from_secs(1)))?;
        s.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
        let mut answer = vec![];
        s.take(64 << 10).read_to_end(&mut answer).map(|_| answer)
    };
    ask().is_ok_and(|a: Vec<u8>| a.windows(9).any(|w| w == b"NS2Upload"))
}

/// Ok: whether the program was replaced, and the new one is to start; and where it is.
async fn run() -> Res<Option<PathBuf>> {
    let mut args = std::env::args().skip(1);
    let (mut state, mut port, mut lan, mut open, mut window) = (None, PORT, false, true, true);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--state" => state = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            "--port" => port = args.next().and_then(|p| p.parse().ok()).ok_or(USAGE)?,
            "--lan" => lan = true,
            "--no-open" => open = false,
            "--background" => (open, window) = (false, false),
            "--version" => {
                println!("ns2upload {}", update::VERSION);
                return Ok(None);
            }
            _ => return Err(USAGE.into()),
        }
    }
    if !window {
        autostart::no_window();
    }
    // The same again, for when the computer starts.
    let mut command = vec![std::env::current_exe()?.display().to_string(), "--background".into()];
    if let Some(s) = &state {
        command.extend(["--state".into(), std::path::absolute(s)?.display().to_string()]);
    }
    if port != PORT {
        command.extend(["--port".into(), port.to_string()]);
    }
    command.extend(lan.then(|| "--lan".into()));
    let state = match state {
        Some(s) => s,
        None => std::env::home_dir().ok_or("no home folder: use --state")?.join(".ns2upload"),
    };
    // After an update the page is open already.
    let again = std::env::var_os(update::AGAIN).is_some();
    open &= !again;
    // The port before the state: a second NS2Upload must not touch what the first one is working with.
    let ip = if lan { Ipv4Addr::UNSPECIFIED } else { Ipv4Addr::LOCALHOST };
    let mut bound = tokio::net::TcpListener::bind(SocketAddr::from((ip, port))).await;
    for _ in 0..40 {
        if !again || bound.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
        bound = tokio::net::TcpListener::bind(SocketAddr::from((ip, port))).await;
    }
    let listener = match bound {
        Ok(l) => l,
        // Started again with a double click: show the first one's page.
        Err(e) if e.kind() == ErrorKind::AddrInUse && open && !lan && running(port) => {
            let here = format!("http://localhost:{port}/");
            println!("NS2Upload is running already: {here}");
            open::that_detached(&here)?;
            return Ok(None);
        }
        Err(e) => return Err(format!("port {port}: {e}. Is NS2Upload running already? Else choose another with --port").into()),
    };
    let app = App::new(state, lan)?;
    if let Some(a) = autostart::Autostart::new(command) {
        let _ = app.autostart.set(a);
        app.renew_autostart();
    }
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
    tokio::spawn(update::watch(app.clone()));
    tokio::select! {
        r = axum::serve(listener, web::router(app.clone())) => r?,
        _ = tokio::signal::ctrl_c() => return Ok(None),
        // The page is still to hear that it worked.
        () = async { app.quit.notified().await; tokio::time::sleep(Duration::from_millis(300)).await } => {}
    }
    Ok(app.again.load(std::sync::atomic::Ordering::Relaxed).then(|| app.program.clone()))
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await.and_then(|new| new.map_or(Ok(()), |p| update::start_again(&p))) {
        eprintln!("{e}");
        // Started with a double click, the window would be gone before anybody could read it.
        if cfg!(windows) && std::io::stdin().is_terminal() {
            eprintln!("Press Enter to close.");
            let _ = std::io::stdin().read_line(&mut String::new());
        }
        std::process::exit(1);
    }
}
