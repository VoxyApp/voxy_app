use std::{sync::Arc, time::Duration};

use crate::{
    Error, Result,
    app::{ServiceCmdRxAsync, ServiceCmdTxAsync, client::ClientHello},
};
use lib_auth::token::{Token, keystore::KeyStore};
use lib_protocol::{
    Envelope, Message, ResumeSecret, StreamType,
    crypto::{hash::Sha256Hash, random::TryRandom, secret::Secret32},
    handler::Handler,
    identifiers::{ConnectionId, IdUuid, SessionId, UserId},
};
use lib_quic::{Session, stream::QuicStream};
use lib_services::gateway::{
    GatewayCommand, GatewayCommandType, GatewayEvent, GatewayEventType::ServerHello,
};
use tracing::info;

pub enum ConnectionCommand {}

pub enum ConnectionEvent {}

pub struct Connection {
    id: ConnectionId,
    quic_session: Session,
}

impl Handler for Connection {
    type Error = Error;

    type Message = ConnectionCommand;

    async fn handle(&mut self, message: Self::Message) -> Result<bool> {
        todo!()
    }

    async fn receive(&mut self) -> Result<Option<Self::Message>> {
        todo!()
    }
}

pub struct ConnectionHandle {}

#[derive(Clone)]
pub struct InnerState {
    service_tx: ServiceCmdTxAsync,
    ks: Arc<KeyStore>,
}

impl InnerState {
    pub fn new(service_tx: ServiceCmdTxAsync, ks: Arc<KeyStore>) -> Self {
        Self { service_tx, ks }
    }
}

pub async fn handle_connection(session: Session, state: InnerState) -> lib_quic::Result<()> {
    // wait for client to open stream
    let (stream_type, send, recv) = QuicStream::accept_bi_with_type(&session).await?;

    // expect control stream
    if stream_type != StreamType::Control {
        return Err(lib_quic::Error::UnexpectedStreamType(
            stream_type,
            StreamType::Control,
        ));
    }

    // create control stream
    info!("client has opened control stream");
    let (mut control_reader, mut control_writer) =
        QuicStream::control_from_parts(send, recv, true)?;

    // wait for client hello
    info!("waiting for client hello");
    let Some(Message { envelope, data }) =
        control_reader.receive_message::<GatewayCommand>().await?
    else {
        panic!("received empty message")
    };

    let GatewayCommand::Connect {
        protocol_version,
        auth_token,
        wanted_streams,
        resume_secret,
    } = envelope.payload
    else {
        panic!("expected client hello");
    };

    // validate access_token
    info!("validating access token");
    let (token, payload) = state.ks.verify_token_bytes(auth_token).unwrap();
    let Some(access_payload) = payload.as_access() else {
        panic!("expected access token");
    };

    let Some(user_id) = access_payload.user_id else {
        panic!("expected user_id in access token");
    };

    // todo: validate resume_secret

    // register connection
    info!("register connection");
    let connection_id = ConnectionId::new(user_id);

    // run connection worker
    info!("run connection worker");

    let resume_secret = ResumeSecret::generate().expect("failed to gen resume_secret");
    // store it somewhere
    let resume_hash = resume_secret.hash();
    info!("{:?}, {:?}", resume_secret, resume_hash);

    // send confirmation
    info!("send server hello");
    let server_hello = Envelope::new(GatewayEvent::ServerHello {
        connection_id,
        resume_secret,
        server_time: 0,
        next_auth_update: 0,
        heartbeat_interval: 0,
        opened_streams: vec![],
        protocol_versions: protocol_version,
        perm_mask: access_payload.perm_mask,
    });
    control_writer.send_message(&server_hello).await?;

    tokio::time::sleep(Duration::from_secs(2)).await;
    // wait??

    Ok(())
}
