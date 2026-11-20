use std::sync::Arc;

use lib_protocol::Envelope;
use lib_protocol::handler::Handler;
use lib_protocol::state::StateHandle;
use lib_transport::StreamTransport;
use lib_transport::quic::transport::QuicTransport;
use lib_transport::stream::reset_code;
use tracing::{debug, error};

use crate::channel::conn_channel;
use crate::client::OrchestratorClient;
use crate::connection::{Connection, ControlParts};
use crate::error::{Error, Result};
use crate::guards::ConnGuard;
use crate::role::ServiceRole;
use crate::stream::{CONTROL_KIND, ControlStreamExt};

/// Per-`QuicServer` handshake context: an orchestrator client and the key
/// store used to verify client tokens. Cloned into every `handle_connection`.
pub struct InnerState<S: ServiceRole> {
    pub orchestrator: OrchestratorClient<S>,
    pub ks: Arc<lib_auth::token::keystore::KeyStore>,
}

impl<S: ServiceRole> Clone for InnerState<S> {
    fn clone(&self) -> Self {
        Self {
            orchestrator: self.orchestrator.clone(),
            ks: self.ks.clone(),
        }
    }
}

impl<S: ServiceRole> InnerState<S> {
    pub fn new(
        orchestrator: OrchestratorClient<S>,
        ks: Arc<lib_auth::token::keystore::KeyStore>,
    ) -> Self {
        Self { orchestrator, ks }
    }
}

/// Entry point for `QuicServer::run`. Logs handshake failures, returns
/// `Ok` regardless — the session is closed by QUIC either way.
#[tracing::instrument(
    skip_all,
    fields(peer = %transport.session().remote_address()),
)]
pub async fn handle_connection<S: ServiceRole>(
    transport: QuicTransport,
    state: InnerState<S>,
) -> lib_transport::Result<()> {
    if let Err(e) = run_handshake::<S>(transport, state).await {
        error!("connection error: {e:?}");
    }
    Ok(())
}

#[tracing::instrument(skip_all, fields(conn = tracing::field::Empty))]
async fn run_handshake<S: ServiceRole>(
    transport: QuicTransport,
    state: InnerState<S>,
) -> Result<()> {
    // 1. Accept control stream
    let (prefix, send, recv) = transport.accept_bi_raw().await.map_err(Error::Quic)?;
    if prefix.kind != CONTROL_KIND {
        return Err(Error::Protocol(format!(
            "expected control kind {:?}, got {:?}",
            CONTROL_KIND, prefix.kind
        )));
    }

    let (mut reader, mut writer) = QuicTransport::control_from_parts(send, recv, prefix.id, true);

    // 2. Read client hello (first control message)
    let client_hello = reader
        .receive_bytes()
        .await
        .map_err(Error::Quic)?
        .ok_or_else(|| Error::Protocol("closed before hello".into()))?;

    // 3. Service handshake — bounded by S::HANDSHAKE_TIMEOUT.
    let addr = transport.session().remote_address();
    let outcome = tokio::time::timeout(
        S::HANDSHAKE_TIMEOUT,
        S::handshake(client_hello, addr, &state.ks, &transport),
    )
    .await
    .map_err(|_| Error::HandshakeTimeout)??;
    tracing::Span::current().record("conn", tracing::field::display(outcome.conn_id));

    // 4. Send response (ServerHello already includes resume_secret)
    let envelope = Envelope::new(outcome.response);
    writer.send_message(&envelope).await.map_err(Error::Quic)?;

    // 5. Register in orchestrator
    let state_handle = StateHandle::new(outcome.state);
    let (state_writer, state_reader) = state_handle.split();
    let (conn_tx, conn_rx) = conn_channel::<S>();

    let _register_outcome = match state
        .orchestrator
        .register(
            outcome.conn_id,
            state_reader,
            outcome.budget.clone(),
            outcome.resume_hash,
            conn_tx,
            prefix.id,
        )
        .await
    {
        Ok(o) => o,
        Err(e) => {
            error!(conn = %outcome.conn_id, "register failed: {e:?}");
            let _ = transport
                .close(reset_code::NO_ERROR, "register failed")
                .await;
            return Err(e);
        }
    };

    // 6. Guard — lives until function returns
    let _guard = ConnGuard::new(outcome.conn_id, state.orchestrator.clone());

    // 7. Notify orchestrator of connection
    state
        .orchestrator
        .peer_connected(outcome.conn_id, outcome.auth, addr);

    // 8. Spawn Connection
    let connection = Connection::<S>::new(
        outcome.conn_id,
        transport,
        state.orchestrator.clone(),
        conn_rx,
        outcome.budget,
        state_writer,
        outcome.opened_streams,
        ControlParts {
            reader,
            writer,
            stream_id: prefix.id,
        },
    );
    let conn_handle = tokio::spawn(connection.run_loop());
    if let Err(e) = conn_handle.await {
        error!(conn = %outcome.conn_id, "join: {e}");
    }

    debug!(conn = %outcome.conn_id, "handshake returning");
    Ok(())
}
