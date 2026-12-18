//! Network switch for the ordinary WebView2 profile. Chromium sends TCP via a
//! loopback SOCKS endpoint. Pause cancels existing streams before acknowledging
//! the switch, including long-lived connections opened before TrySuspend.
use anyhow::{Context, Result, ensure};
use std::{io, net::Ipv4Addr, sync::mpsc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc as channel,
    task::JoinSet,
    time::timeout,
};

type Command = (bool, mpsc::Sender<()>);
pub struct Direct {
    port: u16,
    commands: channel::UnboundedSender<Command>,
}

impl Direct {
    pub fn start() -> Result<Self> {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let (commands, mut rx) = channel::unbounded_channel::<Command>();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        std::thread::Builder::new()
            .name("vexel-network".into())
            .spawn(move || {
                rt.block_on(async move {
                    let Ok(listener) = TcpListener::from_std(listener) else {
                        return;
                    };
                    let mut live = JoinSet::new();
                    let mut paused = false;
                    loop {
                        tokio::select! {
                            biased;
                            cmd=rx.recv()=>{
                                let Some((pause,ack))=cmd else{break};
                                paused=pause;
                                if paused {live.shutdown().await;}
                                let _=ack.send(());
                            }
                            Some(_)=live.join_next(), if !live.is_empty()=>{}
                            incoming=listener.accept()=>match incoming{
                                Ok((stream,_))=>if !paused&&live.len()<512{
                                    live.spawn(async move{let _=relay(stream,port).await;});
                                },
                                Err(_)=>tokio::time::sleep(Duration::from_millis(20)).await
                            }
                        }
                    }
                });
                rt.shutdown_background();
            })?;
        let direct = Self { port, commands };
        direct.pause(false)?;
        Ok(direct)
    }
    pub fn pause(&self, paused: bool) -> Result<()> {
        let (done, ack) = mpsc::channel();
        self.commands
            .send((paused, done))
            .map_err(|_| io::Error::other("Сетевой поток остановлен"))?;
        ack.recv_timeout(Duration::from_secs(2))?;
        Ok(())
    }
    pub fn proxy(&self) -> String {
        format!("socks5h://127.0.0.1:{}", self.port)
    }
    pub fn args(&self) -> String {
        format!(
            r#"--proxy-server=socks5://127.0.0.1:{} --proxy-bypass-list=<-loopback> --host-resolver-rules="MAP * ~NOTFOUND, EXCLUDE 127.0.0.1" --disable-quic --disable-dns-prefetch --force-webrtc-ip-handling-policy=disable_non_proxied_udp"#,
            self.port
        )
    }
}

async fn destination(client: &mut TcpStream, own_port: u16) -> Result<TcpStream> {
    ensure!(client.read_u8().await? == 5);
    let mut buf = [0; 255];
    let size = client.read_u8().await? as usize;
    client.read_exact(&mut buf[..size]).await?;
    ensure!(buf[..size].contains(&0));
    client.write_all(&[5, 0]).await?;
    let mut header = [0; 4];
    client.read_exact(&mut header).await?;
    ensure!(header[..3] == [5, 1, 0]);
    let host = match header[3] {
        1 => Ipv4Addr::from(client.read_u32().await?).to_string(),
        4 => std::net::Ipv6Addr::from(client.read_u128().await?).to_string(),
        3 => {
            let n = client.read_u8().await? as usize;
            client.read_exact(&mut buf[..n]).await?;
            let name = std::str::from_utf8(&buf[..n])?
                .trim_end_matches('.')
                .to_ascii_lowercase();
            ensure!(!name.is_empty() && !name.ends_with(".onion"));
            name
        }
        _ => anyhow::bail!("Address type"),
    };
    let port = client.read_u16().await?;
    ensure!(port != 0 && port != own_port && !matches!(port, 9050 | 9051));
    // Do not stall on an unreachable IPv6 route when IPv4 works (or vice versa).
    let addresses = tokio::net::lookup_host((host.as_str(), port))
        .await?
        .collect::<Vec<_>>();
    let preferred = addresses
        .first()
        .context("Нет адресов для подключения")?
        .is_ipv6();
    let (first, second): (Vec<_>, Vec<_>) = addresses
        .into_iter()
        .partition(|a| a.is_ipv6() == preferred);
    let server = if second.is_empty() {
        TcpStream::connect(first.as_slice()).await?
    } else {
        let primary = TcpStream::connect(first.as_slice());
        tokio::pin!(primary);
        match timeout(Duration::from_millis(220), &mut primary).await {
            Ok(Ok(stream)) => stream,
            Ok(Err(_)) => TcpStream::connect(second.as_slice()).await?,
            Err(_) => {
                let fallback = TcpStream::connect(second.as_slice());
                tokio::pin!(fallback);
                tokio::select! {
                    result=&mut primary=>match result{Ok(s)=>s,Err(_)=>fallback.await?},
                    result=&mut fallback=>match result{Ok(s)=>s,Err(_)=>primary.await?},
                }
            }
        }
    };
    server.set_nodelay(true)?;
    Ok(server)
}
async fn relay(mut client: TcpStream, port: u16) -> Result<()> {
    client.set_nodelay(true)?;
    let Ok(Ok(mut peer)) = timeout(Duration::from_secs(20), destination(&mut client, port)).await
    else {
        client.write_all(&[5, 4, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
        return Ok(());
    };
    client.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
    tokio::io::copy_bidirectional_with_sizes(&mut client, &mut peer, 32768, 32768).await?;
    Ok(())
}

#[test]
fn stops_live_streams_and_reopens() -> Result<()> {
    use std::{
        io::{Read, Write},
        net::{TcpListener, TcpStream},
    };
    let origin = TcpListener::bind(("127.0.0.1", 0))?;
    let gate = Direct::start()?;
    let connect = || -> Result<TcpStream> {
        let mut s = TcpStream::connect(("127.0.0.1", gate.port))?;
        s.set_read_timeout(Some(Duration::from_secs(2)))?;
        s.write_all(&[5, 1, 0, 5, 1, 0, 1, 127, 0, 0, 1])?;
        s.write_all(&origin.local_addr()?.port().to_be_bytes())?;
        let mut answer = [0; 12];
        s.read_exact(&mut answer)?;
        ensure!(answer[..4] == [5, 0, 5, 0]);
        Ok(s)
    };
    let mut client = connect()?;
    let (mut peer, _) = origin.accept()?;
    peer.set_read_timeout(Some(Duration::from_secs(2)))?;
    client.write_all(b"1")?;
    let mut data = [0];
    peer.read_exact(&mut data)?;
    assert_eq!(data, [49]);
    gate.pause(true)?;
    match peer.read(&mut data) {
        Ok(0) => {}
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
            ) => {}
        other => panic!("expected a closed stream, got {other:?}"),
    }
    assert!(connect().is_err());
    gate.pause(false)?;
    connect()?;
    Ok(())
}
