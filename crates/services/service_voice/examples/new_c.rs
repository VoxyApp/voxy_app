use service_framework::stream::models::{
    VoiceControlReader, VoiceControlStreamExt, VoiceControlWriter,
};
use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use lib_auth::{
    client::{AuthClient, AuthConfig},
    token::{Token, payload::AccessPayload},
};
use lib_models::{
    StreamType,
    gateway::{GatewayCommand, GatewayEvent, ProtocolVersions},
    voice_control::VoiceControlEvent,
};
use lib_protocol::{
    Envelope, Lang, Message, ResumeSecret,
    crypto::{random::Random, secret::Secret32},
    identifiers::{ClientId, ConnectionId, IdUuid, StreamId},
};
use lib_transport::quic::transport::QuicTransport;
use lib_transport::stream::{
    StreamGroup, TopologyEffect,
    opened::{OpenedStream, WantedStream},
};
use lib_transport::tls::TlsLoader;
use lib_transport::{StreamSend, StreamTransport};
use lib_transport::{quic::QuicClient, stream::reset_code};
use rustc_hash::FxHashMap;
use service_framework::{
    StreamEvent as FwStreamEvent, StreamEventRx as FwStreamEventRx,
    StreamEventTx as FwStreamEventTx,
    stream::control::{ControlReader, ControlStreamExt, ControlWriter},
    stream_channel as fw_stream_channel,
};
use service_voice::{Error, Result, VoiceService};
use tokio::{
    fs::{File, OpenOptions},
    io::{AsyncReadExt, AsyncWriteExt},
    task::JoinSet,
};
use tracing::{debug, error, info, warn};

// Framework types are generic over ServiceRole; pin to VoiceService so the
// rest of this file keeps its original shape.
type Transport = QuicTransport;
type StreamEvent = FwStreamEvent<VoiceService>;
type StreamEventRx = FwStreamEventRx<VoiceService>;
type StreamEventTx = FwStreamEventTx<VoiceService>;

fn stream_channel() -> (StreamEventTx, StreamEventRx) {
    fw_stream_channel::<VoiceService>()
}

// ============================================================================
// Token + resume helpers
// ============================================================================

async fn exchange_token(refresh_path: &Path) -> Result<Token> {
    if !refresh_path.exists() {
        panic!(
            "refresh token not found in '{}'",
            refresh_path.to_str().unwrap()
        );
    }

    let refresh_token = {
        let mut refresh_file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(refresh_path)
            .await
            .expect(&format!("failed to open file '{:?}'", refresh_path));

        let mut refresh_token = String::new();
        refresh_file
            .read_to_string(&mut refresh_token)
            .await
            .expect(&format!("failed to read file content '{:?}'", refresh_path));

        refresh_token
    };

    let client = AuthClient::new(AuthConfig {
        base_url: "http://localhost:8001".to_string(),
        client_id: ClientId::from_u128(333),
        client_secret: None,
        redirect_uri: "http://localhost:8002/callback".to_string(),
        lang: Lang::Ru,
    });

    let token_response = client.refresh_token(refresh_token.trim()).await?;

    {
        let mut file = File::create(refresh_path).await?;
        file.write_all(token_response.refresh_token.as_bytes())
            .await
            .expect(&format!(
                "failed to write file content '{:?}'",
                refresh_path
            ));
        file.flush().await?;
    }

    Ok(Token::from_base64(&token_response.access_token)?)
}

async fn save_resume_secret(resume_path: &Path, secret: ResumeSecret) -> Result<()> {
    let mut file = File::create(resume_path).await?;
    file.write_all(secret.as_ref()).await?;
    file.flush().await?;
    Ok(())
}

async fn load_resume_secret(resume_path: &Path) -> Result<Option<ResumeSecret>> {
    if !resume_path.exists() {
        warn!("resume token doesn't exists");
        return Ok(None);
    }

    let _file = File::open(resume_path).await?;
    let secret_bytes = lib_utils::file::read_bytes_exact::<32>(resume_path).await?;

    Ok(Some(ResumeSecret::from_secret(Secret32::from_bytes(
        secret_bytes,
    ))))
}

// ============================================================================
// Client supervisor (example-only)
// ============================================================================

struct Slot {
    ty: StreamType,
    tx: StreamEventTx,
}

struct ControlParts {
    reader: ControlReader<Transport>,
    writer: ControlWriter<Transport>,
    stream_id: StreamId,
}

struct ClientConnection {
    id: ConnectionId,
    transport: Transport,
    tasks: JoinSet<(StreamId, StreamType)>,
    slots: FxHashMap<StreamId, Slot>,
    group: StreamGroup,
    control: Option<ControlParts>,
    expected_children: HashSet<StreamId>,
}

impl ClientConnection {
    fn new(
        id: ConnectionId,
        transport: Transport,
        control: ControlParts,
        opened: &[OpenedStream],
    ) -> Self {
        Self {
            id,
            transport,
            tasks: JoinSet::new(),
            slots: FxHashMap::default(),
            group: StreamGroup::new(),
            control: Some(control),
            // OpenedStream: { kind: Kind, id: StreamId }
            expected_children: opened.iter().map(|o| o.id).collect(),
        }
    }

    fn spawn_control(&mut self) {
        let Some(parts) = self.control.take() else {
            warn!(conn = %self.id, "control parts already consumed");
            return;
        };

        let conn_id = self.id;
        let stream_id = parts.stream_id;
        let ty = StreamType::Control;
        let (tx, rx) = stream_channel();

        self.slots.insert(stream_id, Slot { ty, tx });
        if let Err(e) = self.group.set_master(stream_id, ty.kind()) {
            warn!(conn = %conn_id, "set_master: {e}");
        }

        self.tasks.spawn(async move {
            run_control_handler(conn_id, stream_id, parts.reader, parts.writer, rx).await;
            (stream_id, ty)
        });

        info!(conn = %conn_id, %stream_id, "control registered as master");
    }

    async fn accept_children(&mut self) {
        while !self.expected_children.is_empty() {
            let (prefix, send, recv) = match self.transport.accept_bi_raw().await {
                Ok(v) => v,
                Err(e) => {
                    warn!(conn = %self.id, "accept_bi ended: {e}");
                    return;
                }
            };

            if !self.expected_children.remove(&prefix.id) {
                warn!(
                    conn = %self.id,
                    stream_id = %prefix.id,
                    kind = %prefix.kind,
                    "unexpected stream from server, resetting",
                );
                let mut send = send;
                let _ = send.reset(reset_code::PROTOCOL_VIOLATION);
                continue;
            }

            match StreamType::from_kind(prefix.kind) {
                Ok(ty @ StreamType::VoiceControl) => {
                    let (reader, writer) =
                        Transport::voice_control_from_parts(send, recv, prefix.id, true);
                    let (tx, rx) = stream_channel();

                    let conn_id = self.id;
                    let stream_id = prefix.id;

                    self.slots.insert(stream_id, Slot { ty, tx });
                    self.group.add_child(stream_id, ty.kind());

                    self.tasks.spawn(async move {
                        run_voice_control_handler(conn_id, stream_id, reader, writer, rx).await;
                        (stream_id, ty)
                    });

                    info!(conn = %conn_id, %stream_id, "voice_control accepted as child");
                }
                Ok(other) => {
                    warn!(conn = %self.id, stream_id = %prefix.id, ?other, "unhandled kind");
                    let mut send = send;
                    let _ = send.reset(reset_code::PROTOCOL_VIOLATION);
                }
                Err(e) => {
                    warn!(conn = %self.id, stream_id = %prefix.id, "unknown kind: {e}");
                    let mut send = send;
                    let _ = send.reset(reset_code::PROTOCOL_VIOLATION);
                }
            }
        }
    }

    async fn supervise(&mut self) {
        loop {
            let Some(joined) = self.tasks.join_next().await else {
                return;
            };

            match joined {
                Ok((stream_id, ty)) => {
                    self.slots.remove(&stream_id);

                    match self.group.remove(stream_id) {
                        TopologyEffect::MasterClosed { children } => {
                            info!(
                                conn = %self.id,
                                %stream_id,
                                n_children = children.len(),
                                "master closed → shutting down",
                            );

                            for child in children {
                                if let Some(slot) = self.slots.get(&child) {
                                    let _ = slot.tx.try_send(StreamEvent::Close);
                                }
                            }

                            self.tasks.shutdown().await;
                            let _ = self
                                .transport
                                .close(reset_code::NO_ERROR, "master closed")
                                .await;
                            return;
                        }
                        TopologyEffect::ChildClosed { info } => {
                            let child_ty = match StreamType::from_kind(info.kind) {
                                Ok(t) => t,
                                Err(_) => ty,
                            };
                            debug!(conn = %self.id, stream_id = %info.id, ?child_ty, "child closed");

                            if let Some(master_id) = self.group.master() {
                                if let Some(slot) = self.slots.get(&master_id) {
                                    let _ = slot.tx.try_send(StreamEvent::ChildClosed {
                                        stream_id: info.id,
                                        kind: info.kind,
                                    });
                                }
                            }
                        }
                        TopologyEffect::Unknown => {
                            debug!(conn = %self.id, %stream_id, "unknown stream finished");
                        }
                    }
                }
                Err(e) => {
                    error!(conn = %self.id, "worker panicked: {e}");
                    self.tasks.shutdown().await;
                    let _ = self
                        .transport
                        .close(reset_code::INTERNAL_ERROR, "worker panic")
                        .await;
                    return;
                }
            }
        }
    }

    async fn run(mut self) {
        self.spawn_control();
        self.accept_children().await;
        self.supervise().await;
    }
}

// ============================================================================
// Client-side stream handlers (log-only)
// ============================================================================

async fn run_control_handler(
    conn: ConnectionId,
    stream_id: StreamId,
    mut reader: ControlReader<Transport>,
    _writer: ControlWriter<Transport>,
    mut event_rx: StreamEventRx,
) {
    loop {
        tokio::select! {
            msg = reader.receive_message::<GatewayEvent>() => match msg {
                Ok(Some(m)) => {
                    info!(conn = %conn, %stream_id, ?m.envelope.payload, "control event");
                }
                Ok(None) | Err(lib_transport::Error::Eof) => {
                    info!(conn = %conn, %stream_id, "control stream closed");
                    return;
                }
                Err(e) => {
                    warn!(conn = %conn, %stream_id, "control read error: {e}");
                    return;
                }
            },
            ev = event_rx.recv() => match ev {
                Ok(StreamEvent::ChildClosed { stream_id: child, kind }) => {
                    info!(conn = %conn, %stream_id, %child, %kind, "control: child closed");
                }
                Ok(StreamEvent::Close) => {
                    info!(conn = %conn, %stream_id, "control: got Close");
                    return;
                }
                Ok(StreamEvent::Outbound(_)) => {}
                Err(_) => return,
            }
        }
    }
}

async fn run_voice_control_handler(
    conn: ConnectionId,
    stream_id: StreamId,
    mut reader: VoiceControlReader<Transport>,
    _writer: VoiceControlWriter<Transport>,
    mut event_rx: StreamEventRx,
) {
    info!(conn = %conn, %stream_id, "voice_control accepted");

    loop {
        tokio::select! {
            msg = reader.receive_message::<VoiceControlEvent>() => match msg {
                Ok(Some(m)) => {
                    info!(conn = %conn, %stream_id, ?m.envelope.payload, "voice event");
                }
                Ok(None) | Err(lib_transport::Error::Eof) => {
                    info!(conn = %conn, %stream_id, "voice stream closed");
                    return;
                }
                Err(e) => {
                    warn!(conn = %conn, %stream_id, "voice read error: {e}");
                    return;
                }
            },
            ev = event_rx.recv() => match ev {
                Ok(StreamEvent::Close) => {
                    info!(conn = %conn, %stream_id, "voice: got Close");
                    return;
                }
                Ok(_) => {}
                Err(_) => return,
            }
        }
    }
}

// ============================================================================
// main
// ============================================================================

#[tokio::main]
async fn main() -> Result<()> {
    let resume_path = Path::new("./.data/resume");

    let address = std::env::var("ADDRESS").unwrap_or("https://127.0.0.1:54321".to_string());

    tracing_subscriber::fmt().with_env_filter("debug").init();
    TlsLoader::init_provider();

    let auth_token = exchange_token(Path::new("./.data/refresh")).await?;
    let old_resume_secret = load_resume_secret(resume_path).await?;

    const CERT_DER: &[u8] = include_bytes!("../../../../.certs/cert.der");
    let client = QuicClient::with_cert_der(CERT_DER)?;

    // Единственная QUIC-специфичная точка клиента: создание сессии.
    let transport = client
        .connect(address.parse().unwrap())
        .await
        .map_err(|e| {
            error!("connection failed: {e}");
            Error::from(e)
        })?;

    info!("trying to open control stream");
    let control_stream_id = StreamId::rand();
    let (mut control_reader, mut control_writer) =
        transport.open_control(control_stream_id, true).await?;
    info!("control stream has opened");

    let client_hello = Envelope::new(GatewayCommand::Connect {
        protocol_version: ProtocolVersions::current(),
        auth_token: auth_token.raw,
        // WantedStream::new now takes Kind, not StreamType.
        wanted_streams: vec![WantedStream::new(StreamType::VoiceControl.kind())],
        resume_secret: old_resume_secret,
    });
    control_writer.send_message(&client_hello).await?;

    info!("waiting for server hello");
    let Some(Message { envelope, data: _ }) =
        control_reader.receive_message::<GatewayEvent>().await?
    else {
        panic!("received empty message")
    };

    let GatewayEvent::ServerHello {
        connection_id,
        resume_secret,
        server_time: _,
        next_auth_update: _,
        heartbeat_interval: _,
        opened_streams,
        protocol_versions: _,
        perm_mask: _,
    } = envelope.payload
    else {
        panic!("expected server hello");
    };

    info!(conn = %connection_id, "server hello received");
    info!(conn = %connection_id, resume_hash = ?resume_secret.hash(), "resume secret");
    info!(conn = %connection_id, n_streams = opened_streams.len(), "server opened");

    save_resume_secret(resume_path, resume_secret).await?;

    let conn = ClientConnection::new(
        connection_id,
        transport.clone(),
        ControlParts {
            reader: control_reader,
            writer: control_writer,
            stream_id: control_stream_id,
        },
        &opened_streams,
    );

    let mut conn_handle = tokio::spawn(conn.run());

    tokio::task::spawn_blocking(|| {
        let mut s = String::new();
        std::io::stdin().read_line(&mut s)
    })
    .await
    .ok();

    info!("received control command to stop; aborting supervisor");

    conn_handle.abort();
    let _ = conn_handle.await;

    tokio::time::sleep(Duration::from_millis(100)).await;
    let _ = transport.close(reset_code::NO_ERROR, "client done").await;
    info!("client shutdown complete");

    Ok(())
}
