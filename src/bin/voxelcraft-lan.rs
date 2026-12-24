//! Headless LAN protocol exerciser, useful on CI machines without a GPU.
use std::net::SocketAddr;
use std::time::{Duration, Instant};
use voxelcraft::lan::{Connection, Input, Packet, headless};
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut host = None;
    let mut join = None;
    let mut ticks = 200;
    let mut profile = "Loopback".to_string();
    let mut command = None;
    let mut save = None;
    while let Some(arg) = args.next() {
        let value = args.next().ok_or("expected flag value")?;
        match arg.as_str() {
            "--host-lan" => host = Some(value.parse::<SocketAddr>()?),
            "--join" => join = Some(value.parse::<SocketAddr>()?),
            "--ticks" => ticks = value.parse::<u32>()?,
            "--profile" => profile = value,
            "--command" => command = Some(value),
            "--save" => save = Some(std::path::PathBuf::from(value)),
            _ => return Err(format!("unknown flag {arg}").into()),
        }
    }
    if let Some(address) = host {
        let mut server = headless::generated_host(address, 12345)?;
        // v1.5 Track 5: players' progress kept in a folder, and a `quit`
        // line on standard input closing the host (and saving) early.
        let quit = match save {
            Some(dir) => {
                server = server.with_saves(dir)?;
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    for line in std::io::stdin().lines() {
                        if line.is_ok_and(|l| l.trim() == "quit") {
                            let _ = tx.send(());
                        }
                    }
                });
                Some(rx)
            }
            None => None,
        };
        println!("LAN harness listening on {}", server.address());
        for _ in 0..ticks {
            if quit.as_ref().is_some_and(|rx| rx.try_recv().is_ok()) {
                break;
            }
            let start = Instant::now();
            server.step()?;
            std::thread::sleep(headless::STEP.saturating_sub(start.elapsed()));
        }
        server.close();
        println!("LAN harness closed");
        return Ok(());
    }
    if let Some(address) = join {
        let start = Instant::now();
        let mut client = Connection::connect(address, &profile)?;
        let mut chunks = 0;
        let mut connected = false;
        for tick in 1..=ticks {
            for packet in client.poll()? {
                match packet {
                    Packet::Welcome { dimension, .. } => {
                        if !connected {
                            client.host_dimensions().ok_or("missing server dimensions")?.install();
                            connected = true;
                            println!("handshake in {:.2} ms", start.elapsed().as_secs_f64() * 1000.0);
                        }
                        println!("entered {dimension}");
                        if let Some(command) = command.take() {
                            client.send(Packet::Command(command))?;
                        }
                    }
                    Packet::Chunk { .. } => {
                        chunks += 1;
                        if chunks == 1 {
                            println!("first chunk in {:.2} ms", start.elapsed().as_secs_f64() * 1000.0);
                        }
                    }
                    Packet::Chat(message) => println!("{message}"),
                    Packet::StyledChat(json) => println!("{}", voxelcraft::text::decode(&json).words()),
                    Packet::Disconnect(reason) => {
                        println!("{reason}");
                        return Ok(());
                    }
                    _ => {}
                }
            }
            if connected {
                client.send(Packet::Input(Input { sequence: tick, ..Default::default() }))?;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        println!(
            "received {chunks} chunk snapshots, {} bytes; sent {} bytes",
            client.received_bytes, client.sent_bytes
        );
        client.close("Player left");
        return Ok(());
    }
    Err("usage: voxelcraft-lan --host-lan IP:PORT [--save DIR] | --join IP:PORT [--ticks N] [--profile NAME] [--command TEXT]"
        .into())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("LAN: {e}");
        std::process::exit(1);
    }
}
