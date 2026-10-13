//! Команды верхнего координатора и микрошины.

use lib_protocol::Identity;

use crate::channels::BusReceiver;
use crate::error::Result;
use crate::kind::BusKind;
use crate::publisher::PublisherSender;

/// Команды верхнего координатора.
pub enum BusCommand<K: BusKind> {
    Shutdown,

    AddPublisher {
        identity: Identity,
        response_tx: crossfire::oneshot::TxOneshot<Result<PublisherSender<K>>>,
    },

    RemovePublisher {
        identity: Identity,
    },

    AddSubscriber {
        pub_identity: Identity,
        sub_identity: Identity,
        response_tx: crossfire::oneshot::TxOneshot<Result<BusReceiver<K>>>,
    },

    RemoveSubscriber {
        pub_identity: Identity,
        sub_identity: Identity,
    },
}

/// Сообщения микрошины одного паблишера.
pub enum PublisherCommand<K: BusKind> {
    Control(ControlCommand<K>),
    Data(K),
}

/// Управляющие сообщения микрошины.
pub enum ControlCommand<K: BusKind> {
    AddSubscriber {
        identity: Identity,
        response_tx: crossfire::oneshot::TxOneshot<Result<BusReceiver<K>>>,
    },
    RemoveSubscriber {
        identity: Identity,
    },
    Shutdown,
    /// Пользовательская команда конкретной шины.
    Custom(K::InnerCommand),
}
