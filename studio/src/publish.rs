//! Only the in-process publisher knows the stream key. The encoder supplies
//! anonymous H.264/AAC FLV payloads. No arbitrary destination or TLS bypass.
use crate::{
    destination::{Platform, Secret},
    encoder::Quality,
    flv::Hub,
};
use native_tls::TlsConnector;
use rml_rtmp::{
    handshake::{Handshake, HandshakeProcessResult, PeerType},
    sessions::{
        ClientSession, ClientSessionConfig, ClientSessionEvent as Event,
        ClientSessionResult as Reply, PublishRequestType, StreamMetadata,
    },
    time::RtmpTimestamp,
};
use std::{
    io::{self, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::RecvTimeoutError,
    },
    time::{Duration, Instant},
};

const CONNECT: &str = "Could not connect securely. Check your internet connection.";
const DENIED: &str = "Stream rejected. Check the key and that streaming is enabled.";
const LOST: &str = "Connection lost. Check your upload speed or use a lower preset.";
const TIMEOUT: Duration = Duration::from_secs(5);

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Default)]
pub struct Progress {
    pub cancel: AtomicBool,
    draining: AtomicBool,
    pub sent: AtomicU64,
    pub retrying: AtomicBool,
    #[cfg(test)]
    subscribed: AtomicBool,
}

impl Progress {
    pub fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
    /// Existing senders drain to the encoder boundary. Pending attempts
    /// and retries must never connect again during a graceful sign-off.
    pub fn finish(&self) {
        self.draining.store(true, Ordering::Release);
    }
    pub fn stopping(&self) -> bool {
        self.stopped() || self.draining.load(Ordering::Acquire)
    }
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Release);
    }
}

pub struct Broadcast {
    pub platform: Platform,
    pub key: Secret,
    pub test: bool,
}

impl Broadcast {
    pub fn run(mut self, q: Quality, hub: &Hub, progress: &Progress) -> Result<()> {
        if !self.platform.validate(&self.key) || (self.test && self.platform != Platform::Twitch) {
            return Err(DENIED);
        }
        if self.test {
            self.key.push_str("?bandwidthtest=true");
        }
        for attempt in 0..=2 {
            if progress.stopping() {
                return Ok(());
            }
            let result = self.connect(q, hub, progress);
            hub.remove(self.platform as usize);
            if progress.stopped() {
                return Ok(());
            }
            if progress.stopping() {
                // A failed final write on an established connection is still
                // a real error. Never retry an intentional shutdown.
                return if progress.sent.load(Ordering::Relaxed) > 0
                    && !progress.retrying.load(Ordering::Acquire)
                {
                    result
                } else {
                    Ok(())
                };
            }
            if result.is_ok()
                || result == Err(DENIED)
                || attempt == 2
                || progress.sent.load(Ordering::Relaxed) == 0
            {
                return result;
            }
            progress.retrying.store(true, Ordering::Release);
            for _ in 0..(10 << attempt) {
                if progress.stopping() {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        Err(LOST)
    }

    fn connect(&self, q: Quality, hub: &Hub, progress: &Progress) -> Result<()> {
        let (mut tls, socket) = Self::open_tls(self.platform, progress)?;
        let result = self.publish(&mut tls, &socket, q, hub, progress);
        let _ = tls.shutdown();
        result
    }

    fn open_tls(
        platform: Platform,
        progress: &Progress,
    ) -> Result<(native_tls::TlsStream<TcpStream>, TcpStream)> {
        let host = platform.host();
        let start = Instant::now();
        let tcp = (host, 443)
            .to_socket_addrs()
            .map_err(|_| CONNECT)?
            .take_while(|_| !progress.stopping() && start.elapsed() < Duration::from_secs(10))
            .find_map(|addr| TcpStream::connect_timeout(&addr, TIMEOUT).ok())
            .ok_or(CONNECT)?;
        tcp.set_read_timeout(Some(TIMEOUT)).map_err(|_| CONNECT)?;
        tcp.set_write_timeout(Some(TIMEOUT)).map_err(|_| CONNECT)?;
        tcp.set_nodelay(true).map_err(|_| CONNECT)?;
        let socket = tcp.try_clone().map_err(|_| CONNECT)?;
        let tls = TlsConnector::new()
            .map_err(|_| CONNECT)?
            .connect(host, tcp)
            .map_err(|_| CONNECT)?;
        Ok((tls, socket))
    }

    // The public connection and authorization to publish are separate RTMP
    // operations. No key or media is available to the handshake.
    fn open_session(
        platform: Platform,
        io: &mut (impl Read + Write),
        progress: &Progress,
    ) -> Result<ClientSession> {
        let start = Instant::now();
        let mut buf = [0; 16384];
        let mut hs = Handshake::new(PeerType::Client);
        io.write_all(&hs.generate_outbound_p0_and_p1().map_err(|_| CONNECT)?)
            .map_err(|_| CONNECT)?;
        let input = loop {
            if progress.stopping() || start.elapsed() > TIMEOUT * 3 {
                return Err(CONNECT);
            }
            let n = io.read(&mut buf).map_err(|_| CONNECT)?;
            if n == 0 {
                return Err(CONNECT);
            }
            match hs.process_bytes(&buf[..n]).map_err(|_| CONNECT)? {
                HandshakeProcessResult::InProgress { response_bytes } => {
                    io.write_all(&response_bytes).map_err(|_| CONNECT)?;
                }
                HandshakeProcessResult::Completed {
                    response_bytes,
                    remaining_bytes,
                } => {
                    io.write_all(&response_bytes).map_err(|_| CONNECT)?;
                    break remaining_bytes;
                }
            }
        };
        let mut config = ClientSessionConfig::new();
        config.tc_url = Some(platform.url());
        config.flash_version = "FMLE/3.0 (compatible; RES Producer Studio)".to_owned();
        let (mut client, initial) = ClientSession::new(config).map_err(|_| CONNECT)?;
        for reply in initial {
            send(io, reply)?;
        }
        send(
            io,
            client
                .request_connection(platform.app().into())
                .map_err(|_| CONNECT)?,
        )?;
        Self::await_acceptance(
            io,
            &mut client,
            input,
            progress,
            Event::ConnectionRequestAccepted,
        )?;
        Ok(client)
    }

    fn await_acceptance(
        io: &mut (impl Read + Write),
        client: &mut ClientSession,
        mut input: Vec<u8>,
        progress: &Progress,
        expected: Event,
    ) -> Result<()> {
        let failure = if expected == Event::ConnectionRequestAccepted {
            CONNECT
        } else {
            DENIED
        };
        let start = Instant::now();
        let mut buf = [0; 16384];
        loop {
            if progress.stopping() || start.elapsed() > TIMEOUT * 2 {
                return Err(CONNECT);
            }
            if input.is_empty() {
                let n = io.read(&mut buf).map_err(|_| CONNECT)?;
                if n == 0 {
                    return Err(failure);
                }
                input.extend_from_slice(&buf[..n]);
            }
            let mut accepted = false;
            for result in client.handle_input(&input).map_err(|_| failure)? {
                match result {
                    Reply::RaisedEvent(event) if event == expected => accepted = true,
                    other => send(io, other)?,
                }
            }
            // Flush any window and chunk-size replies before the next command.
            if accepted {
                return Ok(());
            }
            input.clear();
        }
    }

    fn publish(
        &self,
        io: &mut (impl Read + Write),
        socket: &TcpStream,
        q: Quality,
        hub: &Hub,
        progress: &Progress,
    ) -> Result<()> {
        let mut client = Self::open_session(self.platform, io, progress)?;
        if progress.stopping() {
            return Ok(());
        }
        send(
            io,
            client
                .request_publishing(self.key.to_string(), PublishRequestType::Live)
                .map_err(|_| DENIED)?,
        )?;
        Self::await_acceptance(
            io,
            &mut client,
            Vec::new(),
            progress,
            Event::PublishRequestAccepted,
        )?;
        let mut buf = [0; 16384];
        let mut meta = StreamMetadata::new();
        meta.encoder = Some("RES Producer Studio".to_owned());
        meta.video_codec_id = Some(7);
        meta.video_width = Some(q.width);
        meta.video_height = Some(q.height);
        meta.video_frame_rate = Some(q.fps as f32);
        meta.video_bitrate_kbps = Some(q.kbps);
        meta.audio_codec_id = Some(10);
        meta.audio_bitrate_kbps = Some(128);
        meta.audio_sample_rate = Some(48000);
        meta.audio_channels = Some(2);
        meta.audio_is_stereo = Some(true);
        send(io, client.publish_metadata(&meta).map_err(|_| DENIED)?)?;
        let rx = hub.subscribe(self.platform as usize);
        if progress.stopping() {
            return Ok(());
        }
        #[cfg(test)]
        progress.subscribed.store(true, Ordering::Release);
        let mut started = false;
        let mut last_poll = Instant::now();
        let mut last_data = Instant::now();
        while !progress.stopped() {
            // Keep servicing pings, acknowledgements and late rejections even
            // when the presenter is on a static slide or a break.
            if last_poll.elapsed() >= Duration::from_millis(100) {
                socket.set_nonblocking(true).map_err(|_| LOST)?;
                let read = io.read(&mut buf);
                socket.set_nonblocking(false).map_err(|_| LOST)?;
                match read {
                    Ok(0) => return Err(LOST),
                    Ok(n) => {
                        for result in client.handle_input(&buf[..n]).map_err(|_| LOST)? {
                            send(io, result)?;
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                    Err(_) => return Err(LOST),
                }
                last_poll = Instant::now();
            }
            let tag = match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(tag) => tag,
                Err(RecvTimeoutError::Timeout) if last_data.elapsed() < Duration::from_secs(8) => {
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) if progress.stopping() => break,
                Err(_) => return Err(LOST),
            };
            if progress.stopped() {
                break;
            }
            last_data = Instant::now();
            let ts = RtmpTimestamp::new(tag.ms);
            let count = tag.data.len() as u64;
            let keyframe = tag.is_keyframe();
            let reply = if tag.video {
                client.publish_video_data(tag.data, ts, false)
            } else {
                client.publish_audio_data(tag.data, ts, false)
            };
            send(io, reply.map_err(|_| LOST)?)?;
            started |= keyframe;
            if started {
                progress.sent.fetch_add(count, Ordering::Relaxed);
                progress.retrying.store(false, Ordering::Release);
            }
        }
        if let Ok(replies) = client.stop_publishing() {
            for reply in replies {
                let _ = send(io, reply);
            }
        }
        Ok(())
    }
}

fn send(io: &mut impl Write, result: Reply) -> Result<()> {
    match result {
        Reply::OutboundResponse(packet) => io.write_all(&packet.bytes).map_err(|_| LOST),
        Reply::RaisedEvent(Event::ConnectionRequestRejected { .. }) => Err(DENIED),
        Reply::RaisedEvent(Event::UnhandleableOnStatusCode { code })
            if [
                "BadName",
                "Failed",
                "Rejected",
                "Denied",
                "InvalidApp",
                "NoAccess",
            ]
            .iter()
            .any(|part| code.contains(part)) =>
        {
            Err(DENIED)
        }
        Reply::RaisedEvent(Event::UnhandleableOnStatusCode { code })
            if code.ends_with("Stop") || code.ends_with("Closed") =>
        {
            Err(LOST)
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::encoder::{Codec, Encoder};
    use std::{net::TcpListener, sync::Arc, thread};

    #[test]
    #[ignore = "opt-in outbound network check, only TLS and RTMP connect, no publishing"]
    fn public_ingest_handshakes_without_keys_or_media() {
        let mut failed = Vec::new();
        let progress = Progress::default();
        for platform in Platform::BOTH {
            let check = Broadcast::open_tls(platform, &progress).and_then(|(mut tls, _)| {
                println!("{} TLS verified", platform.label());
                Broadcast::open_session(platform, &mut tls, &progress)?;
                println!(
                    "{} accepted an RTMP connection without publishing",
                    platform.label()
                );
                let _ = tls.shutdown();
                Ok(())
            });
            if let Err(reason) = check {
                failed.push((platform, reason));
            }
        }
        assert!(failed.is_empty(), "{failed:?}");
    }

    #[test]
    fn send_real_h264_and_aac_to_two_local_ingest_servers() {
        run_local_outputs(false, Quality::new(320, 180, 30, 500), Codec::Cpu);
    }

    #[test]
    fn encrypted_dual_stream_and_recording() {
        // The default connector must reject a self-signed test certificate.
        // Use a dedicated listener because Schannel can finish the handshake
        // on the server side before reporting client-side trust failure.
        let unused = TcpListener::bind("127.0.0.1:0").unwrap();
        let (listener, port, _) = start_tls_listener(unused.local_addr().unwrap().port());
        let untrusted = TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).unwrap();
        untrusted.set_read_timeout(Some(TIMEOUT)).unwrap();
        untrusted.set_write_timeout(Some(TIMEOUT)).unwrap();
        assert!(
            TlsConnector::new()
                .unwrap()
                .connect("localhost", untrusted)
                .is_err()
        );
        let _ = listener.join().unwrap();
        run_local_outputs(true, Quality::new(320, 180, 30, 500), Codec::Cpu);
    }

    #[test]
    #[ignore = "requires a hardware H.264 encoder at 1080p60, uses loopback only"]
    fn hardware_dual_stream_and_recording() {
        let q = Quality::PRESETS[3];
        let codec = crate::encoder::detect(q);
        assert_ne!(codec, Codec::Cpu, "No hardware H.264 encoder at 1080p60");
        run_local_outputs(true, q, codec);
    }

    fn start_tls_listener(
        target: u16,
    ) -> (
        thread::JoinHandle<io::Result<()>>,
        u16,
        native_tls::Certificate,
    ) {
        use rustls::{ServerConfig, ServerConnection, StreamOwned, pki_types::PrivatePkcs8KeyDer};
        let identity = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        let cert = identity.cert.der().clone();
        let trust = native_tls::Certificate::from_der(cert.as_ref()).unwrap();
        let key = PrivatePkcs8KeyDer::from(identity.signing_key.serialize_der());
        #[expect(
            deprecated,
            reason = "The loopback-only test peer shares rcgen's ring dependency. Windows handles production TLS."
        )]
        let provider = rustls::crypto::ring::default_provider();
        let config = ServerConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert], key.into())
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            listener.set_nonblocking(true)?;
            let waiting = Instant::now();
            let mut socket = loop {
                match listener.accept() {
                    Ok((socket, _)) => break socket,
                    Err(e)
                        if e.kind() == io::ErrorKind::WouldBlock && waiting.elapsed() < TIMEOUT =>
                    {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => return Err(e),
                }
            };
            socket.set_nonblocking(false)?;
            socket.set_read_timeout(Some(TIMEOUT))?;
            socket.set_write_timeout(Some(TIMEOUT))?;
            let mut connection =
                ServerConnection::new(Arc::new(config)).map_err(io::Error::other)?;
            while connection.is_handshaking() {
                connection.complete_io(&mut socket)?;
            }
            let backend = ([127, 0, 0, 1], target).into();
            let waiting = Instant::now();
            let mut sink = loop {
                match TcpStream::connect_timeout(&backend, Duration::from_millis(60)) {
                    Ok(stream) => break stream,
                    Err(_) if waiting.elapsed() < TIMEOUT => {
                        thread::sleep(Duration::from_millis(10))
                    }
                    Err(e) => return Err(e),
                }
            };
            sink.set_write_timeout(Some(TIMEOUT))?;
            for stream in [&socket, &sink] {
                stream.set_nodelay(true)?;
                stream.set_read_timeout(Some(Duration::from_millis(3)))?;
            }
            // One worker owns the bidirectional TLS state. Both socket
            // reads are bounded so a silent peer cannot starve the other.
            let mut client = StreamOwned::new(connection, socket);
            let mut buffer = [0; 32768];
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(30) {
                if !relay(&mut client, &mut sink, &mut buffer)?
                    || !relay(&mut sink, &mut client, &mut buffer)?
                {
                    return Ok(());
                }
            }
            Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Local relay stalled",
            ))
        });
        (server, port, trust)
    }

    fn relay(src: &mut impl Read, dst: &mut impl Write, buf: &mut [u8]) -> io::Result<bool> {
        match src.read(buf) {
            Ok(0) => Ok(false),
            Ok(n) => {
                dst.write_all(&buf[..n])?;
                dst.flush()?;
                Ok(true)
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                Ok(true)
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::ConnectionReset
                        | io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::ConnectionAborted
                ) =>
            {
                Ok(false)
            }
            Err(e) => Err(e),
        }
    }
    /// A real RTMP listener bound to loopback. Hold the socket from bind
    /// through accept so concurrent tests cannot take the selected port.
    fn ingest(listener: TcpListener, platform: Platform) -> Vec<crate::flv::Tag> {
        use crate::flv::Tag;
        use rml_rtmp::sessions::{
            ServerSession, ServerSessionConfig, ServerSessionEvent as Event,
            ServerSessionResult as Reply,
        };
        let (mut tcp, addr) = listener.accept().unwrap();
        assert!(addr.ip().is_loopback());
        tcp.set_read_timeout(Some(TIMEOUT * 3)).unwrap();
        tcp.set_write_timeout(Some(TIMEOUT)).unwrap();
        tcp.set_nodelay(true).unwrap();
        let mut buf = [0; 16384];
        let mut handshake = Handshake::new(PeerType::Server);
        let remaining = loop {
            let n = tcp.read(&mut buf).unwrap();
            assert_ne!(n, 0);
            match handshake.process_bytes(&buf[..n]).unwrap() {
                HandshakeProcessResult::InProgress { response_bytes } => {
                    tcp.write_all(&response_bytes).unwrap()
                }
                HandshakeProcessResult::Completed {
                    response_bytes,
                    remaining_bytes,
                } => {
                    tcp.write_all(&response_bytes).unwrap();
                    break remaining_bytes;
                }
            }
        };
        let (mut session, initial) = ServerSession::new(ServerSessionConfig::new()).unwrap();
        let mut messages = std::collections::VecDeque::from(initial);
        messages.extend(session.handle_input(&remaining).unwrap());
        let mut media = vec![];
        loop {
            while let Some(reply) = messages.pop_front() {
                match reply {
                    Reply::OutboundResponse(p) => tcp.write_all(&p.bytes).unwrap(),
                    Reply::RaisedEvent(Event::ConnectionRequested {
                        request_id,
                        app_name,
                    }) => {
                        assert_eq!(app_name, platform.app());
                        messages.extend(session.accept_request(request_id).unwrap())
                    }
                    Reply::RaisedEvent(Event::PublishStreamRequested {
                        request_id,
                        app_name,
                        stream_key,
                        ..
                    }) => {
                        assert_eq!(app_name, platform.app());
                        assert_eq!(stream_key, "public-synthetic-test");
                        messages.extend(session.accept_request(request_id).unwrap())
                    }
                    Reply::RaisedEvent(Event::AudioDataReceived {
                        timestamp, data, ..
                    }) => media.push(Tag {
                        video: false,
                        ms: timestamp.value,
                        data,
                    }),
                    Reply::RaisedEvent(Event::VideoDataReceived {
                        timestamp, data, ..
                    }) => media.push(Tag {
                        video: true,
                        ms: timestamp.value,
                        data,
                    }),
                    _ => {}
                }
            }
            match tcp.read(&mut buf) {
                Ok(0) => break,
                Err(e) if e.kind() == io::ErrorKind::ConnectionReset => break,
                Ok(n) => messages.extend(session.handle_input(&buf[..n]).unwrap()),
                Err(e) => panic!("Local RTMP peer failed. {e}"),
            }
        }
        media
    }

    type LocalPeer = (
        Arc<Progress>,
        thread::JoinHandle<Result<()>>,
        thread::JoinHandle<Vec<crate::flv::Tag>>,
    );
    pub(crate) fn local_peer(
        encrypt: bool,
        q: Quality,
        platform: Platform,
        hub: &Hub,
    ) -> LocalPeer {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = socket.local_addr().unwrap().port();
        let receiver = thread::spawn(move || ingest(socket, platform));
        let listener = encrypt.then(|| start_tls_listener(port));
        let port = listener.as_ref().map_or(port, |(_, local, _)| *local);
        let start = Instant::now();
        let mut tcp = loop {
            if let Ok(tcp) = TcpStream::connect_timeout(
                &([127, 0, 0, 1], port).into(),
                Duration::from_millis(150),
            ) {
                break tcp;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "local receiver not ready"
            );
        };
        tcp.set_read_timeout(Some(TIMEOUT)).unwrap();
        tcp.set_write_timeout(Some(TIMEOUT)).unwrap();
        let control = tcp.try_clone().unwrap();
        let progress = Arc::new(Progress::default());
        let p = progress.clone();
        let output = hub.clone();
        let client = thread::spawn(move || {
            let target = Broadcast {
                platform,
                key: Secret::new("public-synthetic-test".into()),
                test: false,
            };
            if let Some((server, _, cert)) = listener {
                let connector = TlsConnector::builder()
                    .disable_built_in_roots(true)
                    .add_root_certificate(cert)
                    .build()
                    .unwrap();
                let mut tls = connector.connect("localhost", tcp).unwrap();
                let result = target.publish(&mut tls, &control, q, &output, &p);
                let _ = tls.shutdown();
                let _ = control.shutdown(std::net::Shutdown::Both);
                drop(tls);
                server.join().unwrap().unwrap();
                return result;
            }
            let result = target.publish(&mut tcp, &control, q, &output, &p);
            let _ = tcp.shutdown(std::net::Shutdown::Both);
            result
        });
        (progress, client, receiver)
    }

    fn run_local_outputs(encrypt: bool, q: Quality, codec: Codec) {
        const CHECK_MS: u64 = 4000;
        const TAKE_MS: u64 = CHECK_MS + 500;
        const MUTE_MS: u64 = 3200;
        let hub = Hub::default();
        let mut streams = Vec::new();
        for platform in Platform::BOTH {
            streams.push(local_peer(encrypt, q, platform, &hub));
        }
        let root = tempfile::tempdir().unwrap();
        let folder = root.path();
        let recording = Arc::new(Progress::default());
        let flag = recording.clone();
        let rx = hub.subscribe(0);
        let dir = folder.to_path_buf();
        let recorder = thread::spawn(move || crate::recording::record(q, &dir, rx, &flag));
        let video = folder.join("intro.mp4");
        crate::rehearsal::sample_clip(&video);
        let clip = crate::clip::Clip::open(&video, crate::scene::Scene::Starting, q).unwrap();
        let mut encoder = Encoder::start(q, codec, hub).unwrap();
        // Wait for both local subscriptions before sending the first IDR.
        // A late subscriber would intentionally skip to the next keyframe.
        let wait = Instant::now();
        while streams
            .iter()
            .any(|(p, ..)| !p.subscribed.load(Ordering::Acquire))
        {
            assert!(wait.elapsed() < TIMEOUT, "Local receiver was not ready");
            thread::sleep(Duration::from_millis(5));
        }
        let fps = u64::from(q.fps);
        let start = Instant::now();
        // Give the encoder and the two sockets a short lead-out. Stopping a
        // stream is immediate, whereas the file writer flushes every packet.
        for index in 0..TAKE_MS * fps / 1000 {
            let ms = index * 1000 / fps;
            // The same looped scene frames and PCM go to the MP4 and both
            // simulated ingest endpoints. Exercise mute while transmitting.
            let pcm = loop {
                let pcm = clip.advance((48000 / fps) as usize, if ms < MUTE_MS { 0.5 } else { 0. });
                if clip.picture().is_some() {
                    break pcm;
                }
                assert!(!clip.failed() && start.elapsed() < Duration::from_secs(5));
                thread::sleep(Duration::from_millis(5));
            };
            let pixels = clip.picture().unwrap();
            encoder.push(ms, &pixels, pcm).unwrap();
            let target = Duration::from_secs_f64((index + 1) as f64 / fps as f64);
            thread::sleep(target.saturating_sub(start.elapsed()));
        }
        drop(clip);
        std::fs::remove_file(video).unwrap();
        for (p, ..) in &streams {
            p.stop();
        }
        let mut outputs = vec![];
        for (p, client, receiver) in streams {
            client.join().unwrap().unwrap();
            assert!(p.sent.load(Ordering::Relaxed) > 0);
            let mut tags = receiver.join().unwrap();
            assert!(tags.windows(2).all(|w| w[0].ms <= w[1].ms));
            tags.retain(|tag| u64::from(tag.ms) < CHECK_MS);
            outputs.push(tags);
        }
        recording.stop();
        encoder.finish().unwrap();
        let file = recorder.join().unwrap().unwrap().path;
        assert_eq!(outputs.len(), 2);
        let packets = |t: &crate::flv::Tag| (t.ms, t.video, t.data.clone());
        assert!(
            outputs[0]
                .iter()
                .map(packets)
                .eq(outputs[1].iter().map(packets)),
            "The two receivers got different packets or timestamps"
        );
        for tags in outputs {
            let frames = tags.iter().filter(|t| t.video && t.data[1] == 1).count();
            let keys = tags
                .iter()
                .filter(|t| t.is_keyframe())
                .map(|t| t.ms)
                .collect::<Vec<_>>();
            eprintln!(
                "{} {}: {frames} video frames, keyframes at {keys:?} ms",
                codec.name(),
                q.label()
            );
            assert_eq!(frames as u64, CHECK_MS * fps / 1000);
            let audio = tags.iter().filter(|t| !t.video && t.data[1] == 1).count();
            assert_eq!(audio as u64, (CHECK_MS * 48).div_ceil(1024));
            assert_eq!(keys.first(), Some(&0));
            assert!(keys.iter().any(|t| *t > 0 && *t <= 2000));
            let received = folder.join("received.mp4");
            let mut file = recordbyme::mp4::Writer::live(
                std::fs::File::create_new(&received).unwrap(),
                q,
                Some("loopback"),
            )
            .unwrap();
            for tag in &tags {
                file.push(tag).unwrap()
            }
            file.finish().unwrap();
            crate::rehearsal::check_movie(&received);
            let samples = crate::rehearsal::samples(&received);
            let peak = |block: &[[i16; 2]]| {
                block
                    .as_flattened()
                    .iter()
                    .map(|s| s.unsigned_abs())
                    .max()
                    .unwrap()
            };
            assert!(
                samples.len() > MUTE_MS as usize * 48 + 4800,
                "{} audio samples",
                samples.len()
            );
            let level = peak(&samples[..48000]);
            assert!((700..2600).contains(&level), "received peak {level}");
            assert!(peak(&samples[samples.len() - 4800..]) < 12);
            std::fs::remove_file(received).unwrap();
        }
        assert!(file.metadata().unwrap().len() > 1000);
        crate::rehearsal::check_movie(&file);
        let info = crate::edit::media::Info::probe(&file).unwrap();
        assert_eq!((info.width, info.height), (q.width, q.height));
        assert!(
            (info.duration - TAKE_MS as f64).abs() < 40.,
            "Recorded {} ms",
            info.duration
        );
        root.close().unwrap();
    }
}
