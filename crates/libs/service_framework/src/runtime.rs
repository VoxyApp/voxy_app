use lib_auth::token::keystore::KeyStore;
use std::marker::PhantomData;
use std::sync::Arc;

use crate::channel::{OrchCmdTx, orchestrator_channel};
use crate::client::OrchestratorClient;
use crate::handshake::InnerState;
use crate::orchestrator::OrchestratorLogic;
use crate::role::ServiceRole;
use crate::service::{Service, ServiceHandle};

pub struct Runtime<S: ServiceRole, L: OrchestratorLogic<S>> {
    _marker: PhantomData<(S, L)>,
}

impl<S: ServiceRole, L: OrchestratorLogic<S>> Runtime<S, L> {
    pub fn spawn(
        ks: Arc<KeyStore>,
        channel_size: usize,
    ) -> (ServiceHandle, InnerState<S>, OrchCmdTx<S>) {
        let (tx, rx) = orchestrator_channel::<S>(channel_size);
        let anchor_tx = tx.clone();
        let service = Service::<S, L>::new(rx);
        let handle = service.spawn();
        let client = OrchestratorClient::new(tx);
        let inner = InnerState::new(client, ks);
        (handle, inner, anchor_tx)
    }
}
