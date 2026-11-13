use std::path::{Path, PathBuf};

use lib_auth::{
    client::{AuthClient, AuthConfig},
    token::{Token, payload::AccessPayload},
};
use lib_protocol::{
    Encoder, Envelope, Lang, Message, ResumeSecret, StreamType, StreamTypeMask,
    bytes::Bytes,
    crypto::secret::Secret32,
    identifiers::{ClientId, IdUuid},
};
use lib_quic::{client::QuicClient, stream::QuicStream, tls::TlsLoader};
use lib_services::gateway::{GatewayCommand, GatewayEvent, ProtocolVersions};
use serde::{Deserialize, Serialize};
use service_voice::{Error, Result};
use tokio::{
    fs::{File, OpenOptions},
    io::{AsyncReadExt, AsyncWriteExt},
};
use tracing::{error, info, warn};

async fn exchange_token(refresh_path: &Path) -> Result<Token> {
    // check refresh token exists
    if !refresh_path.exists() {
        panic!(
            "refresh token not found in '{}'",
            refresh_path.to_str().unwrap()
        );
    }

    let refresh_token = {
        // open refresh file
        let mut refresh_file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(refresh_path)
            .await
            .expect(&format!("failed to open file '{:?}'", refresh_path));

        // read refresh file
        let mut refresh_token = String::new();
        refresh_file
            .read_to_string(&mut refresh_token)
            .await
            .expect(&format!("failed to read file content '{:?}'", refresh_path));

        refresh_token
    };

    // create client
    let client = AuthClient::new(AuthConfig {
        base_url: "http://localhost:8001".to_string(),
        client_id: ClientId::from_u128(333),
        client_secret: None, // public client
        redirect_uri: "http://localhost:8002/callback".to_string(),
        lang: Lang::Ru,
    });

    // get new tokens
    let token_response = client.refresh_token(refresh_token.trim()).await?;

    // save new refresh token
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

    // parse new token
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

    let file = File::open(resume_path).await?;

    let secret_bytes = lib_utils::file::read_bytes_exact::<32>(resume_path).await?;

    Ok(Some(ResumeSecret::from_secret(Secret32::from_bytes(
        secret_bytes,
    ))))
}

/// new client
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

    // connect to an address
    let session = client
        .connect(address.parse().unwrap())
        .await
        .map_err(|e| {
            error!("connection failed: {e}");
            Error::from(e)
        })?;

    // open control stream
    info!("trying to open control stream");
    let (mut control_reader, mut control_writer) = QuicStream::open_control(&session, true).await?;
    info!("control stream has opened");

    // send client_hello
    let client_hello = Envelope::new(GatewayCommand::Connect {
        protocol_version: ProtocolVersions::current(),
        auth_token: auth_token.raw,
        wanted_streams: StreamTypeMask::new().add_type(StreamType::VoiceControl),
        resume_secret: old_resume_secret,
    });
    control_writer.send_message(&client_hello).await?;

    // waiting for server hello
    info!("waiting for server hello");
    let Some(Message { envelope, data }) = control_reader.receive_message::<GatewayEvent>().await?
    else {
        panic!("received empty message")
    };

    info!("received server hello");

    let GatewayEvent::ServerHello {
        connection_id,
        resume_secret,
        server_time,
        next_auth_update,
        heartbeat_interval,
        opened_streams,
        protocol_versions,
        perm_mask,
    } = envelope.payload
    else {
        panic!("expected server hello");
    };

    info!("conn with id: {}", connection_id);
    info!("conn with resume_secret: {:?}", resume_secret.hash());

    // update resume_secret
    save_resume_secret(resume_path, resume_secret).await?;

    // Ждём Ctrl+D / Enter — НЕ блокируя tokio worker
    tokio::task::spawn_blocking(|| {
        let mut s = String::new();
        std::io::stdin().read_line(&mut s)
    })
    .await
    .ok();

    info!("Received command to stop program...");

    Ok(())
}
