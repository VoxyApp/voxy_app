use std::path::Path;

use lib_auth::{
    client::{AuthClient, AuthConfig},
    token::{Token, payload::AccessPayload},
};
use lib_protocol::{
    Encoder, Envelope, Lang, Message, ResumeSecret,
    bytes::Bytes,
    crypto::{random::Random, secret::Secret32},
    identifiers::{ClientId, IdUuid, StreamId},
};
use lib_quic::{client::QuicClient, stream::QuicStream, tls::TlsLoader};
use lib_services::{
    gateway::{GatewayCommand, GatewayEvent, ProtocolVersions, WantedStream},
    stream_kinds::{ControlStreamExt, VoiceControlStreamExt},
    stream_type::StreamType,
};
use service_voice::{Error, Result};
use tokio::{
    fs::{File, OpenOptions},
    io::{AsyncReadExt, AsyncWriteExt},
};
use tracing::{error, info, warn};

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

#[tokio::main]
async fn main() -> Result<()> {
    let resume_path = Path::new("./.data/resume");

    let address = std::env::var("ADDRESS").unwrap_or("https://127.0.0.1:54321".to_string());

    tracing_subscriber::fmt().with_env_filter("info").init();
    TlsLoader::init_provider();

    let auth_token = exchange_token(Path::new("./.data/refresh")).await?;
    let old_resume_secret = load_resume_secret(resume_path).await?;

    const CERT_DER: &[u8] = include_bytes!("../../../../.certs/cert.der");
    let client = QuicClient::with_cert_der(CERT_DER)?;

    let session = client
        .connect(address.parse().unwrap())
        .await
        .map_err(|e| {
            error!("connection failed: {e}");
            Error::from(e)
        })?;

    // Control is the only client-initiated stream.
    info!("trying to open control stream");
    let control_stream_id = StreamId::rand();
    let (mut control_reader, mut control_writer) =
        QuicStream::open_control(&session, control_stream_id, true).await?;
    info!("control stream has opened");

    let client_hello = Envelope::new(GatewayCommand::Connect {
        protocol_version: ProtocolVersions::current(),
        auth_token: auth_token.raw,
        wanted_streams: vec![WantedStream::new(StreamType::VoiceControl)],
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

    info!("conn with id: {}", connection_id);
    info!("conn with resume_secret: {:?}", resume_secret.hash());
    info!("server opened {} streams", opened_streams.len());

    save_resume_secret(resume_path, resume_secret).await?;

    // Accept server-initiated streams by stream_id from opened_streams.
    let mut expected: std::collections::HashMap<StreamId, StreamType> =
        opened_streams.iter().map(|o| (o.stream_id, o.ty)).collect();

    // Keep every accepted stream alive: dropping `SendStream` sends FIN,
    // which makes the server's reader see EOF immediately.
    let mut _active: Vec<(
        lib_services::stream_kinds::VoiceControlReader,
        lib_services::stream_kinds::VoiceControlWriter,
    )> = Vec::new();

    while !expected.is_empty() {
        let (prefix, send, recv) = match QuicStream::accept_bi_raw(&session).await {
            Ok(v) => v,
            Err(e) => {
                warn!("accept_bi ended: {e}");
                break;
            }
        };
        match expected.remove(&prefix.id) {
            Some(StreamType::VoiceControl) => {
                info!(stream_id = %prefix.id, "accepted VoiceControl");
                let pair = QuicStream::voice_control_from_parts(send, recv, prefix.id, true);
                _active.push(pair);
                // TODO: spawn a real handler that consumes `reader` / `writer`.
            }
            Some(other) => {
                warn!(stream_id = %prefix.id, ?other, "unhandled kind");
            }
            None => {
                warn!(stream_id = %prefix.id, "unexpected stream from server");
            }
        }
    }

    // Send one command on the first voice_control stream, if any.
    if let Some((_reader, writer)) = _active.first_mut() {
        let cmd = Envelope::new(GatewayCommand::Heartbeat {
            kind: lib_protocol::HeartbeatKind::Ping,
        });
        writer.send_message(&cmd).await?;
        info!("sent heartbeat on voice_control");
    }

    tokio::task::spawn_blocking(|| {
        let mut s = String::new();
        std::io::stdin().read_line(&mut s)
    })
    .await
    .ok();

    info!(
        "Received control command to stop; dropping {} stream(s)",
        _active.len()
    );
    info!("Received command to stop program...");
    Ok(())
}
