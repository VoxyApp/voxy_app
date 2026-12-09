//! Serial request driver: one outstanding request prevents bounded-queue loss.
use crate::message_server::{ConversationId, Cursor, MessageDto, PAYLOAD_VERSION};
use crate::storage::{self, Command, Completion, Event, MessageCache, Request, SubmitError};
use lib_protocol::codec;

#[derive(Debug)]
pub(crate) struct Cache {
    handle: MessageCache,
    next_id: u64,
}

impl Cache {
    pub async fn ready(mut handle: MessageCache) -> Result<Self, String> {
        match handle.recv().await.map_err(|e| e.to_string())? {
            Event::Ready { .. } => Ok(Self { handle, next_id: 0 }),
            Event::Failed { error, .. } => Err(error.to_string()),
            _ => Err("unexpected cache startup event".into()),
        }
    }

    pub async fn execute(&mut self, command: Command) -> Result<Completion, String> {
        self.next_id += 1;
        let id = self.next_id;
        let mut request = Request { id, command };
        loop {
            match self.handle.try_submit(request) {
                Ok(()) => break,
                Err(SubmitError::Full(owned)) => {
                    request = owned;
                    tokio::time::sleep(std::time::Duration::from_millis(1)).await;
                }
                Err(SubmitError::Closed(_)) => return Err("cache command channel closed".into()),
                Err(SubmitError::Invalid { error, .. }) => return Err(error.to_string()),
            }
        }
        match self.handle.recv().await.map_err(|e| e.to_string())? {
            Event::Completed {
                request_id, result, ..
            } if request_id == id => result.map_err(|e| e.to_string()),
            Event::Failed { error, .. } => Err(error.to_string()),
            _ => Err("unexpected cache completion".into()),
        }
    }

    pub async fn before(
        &mut self,
        conversation: ConversationId,
        cursor: Option<Cursor>,
    ) -> Result<Vec<storage::StoredMessage>, String> {
        match self
            .execute(Command::Before {
                conversation: storage_conversation(conversation),
                cursor: cursor.map(|c| storage::Cursor {
                    sequence: storage::Sequence(c.sequence),
                    id: c.id,
                }),
                limit: crate::message_server::PAGE_SIZE,
            })
            .await?
        {
            Completion::Page(messages) => Ok(messages),
            _ => Err("cache did not return a page".into()),
        }
    }

    pub async fn after(
        &mut self,
        conversation: ConversationId,
        cursor: Option<Cursor>,
    ) -> Result<Vec<storage::StoredMessage>, String> {
        match self
            .execute(Command::After {
                conversation: storage_conversation(conversation),
                cursor: cursor.map(|c| storage::Cursor {
                    sequence: storage::Sequence(c.sequence),
                    id: c.id,
                }),
                limit: crate::message_server::PAGE_SIZE,
            })
            .await?
        {
            Completion::Page(messages) => Ok(messages),
            _ => Err("cache did not return a page".into()),
        }
    }

    pub async fn write(
        &mut self,
        conversation: ConversationId,
        messages: Vec<storage::StoredMessage>,
    ) -> Result<(), String> {
        match self
            .execute(Command::Write {
                conversation: storage_conversation(conversation),
                messages,
            })
            .await?
        {
            Completion::Written => Ok(()),
            _ => Err("cache did not acknowledge write".into()),
        }
    }

    pub async fn accept(
        &mut self,
        conversation: ConversationId,
        nonce: lib_protocol::identifiers::MessageId,
        payload: Vec<u8>,
    ) -> Result<storage::StoredMessage, String> {
        match self
            .execute(Command::ServerAccept(storage::ServerAccept {
                conversation: storage_conversation(conversation),
                nonce,
                payload: storage::Payload(payload),
            }))
            .await?
        {
            Completion::Accepted { message, .. } => Ok(message),
            _ => Err("cache did not acknowledge server accept".into()),
        }
    }

    pub async fn put_pending(&mut self, pending: &super::PendingMessage) -> Result<(), String> {
        self.execute(Command::PendingPut(storage::PendingMessage {
            conversation: storage_conversation(pending.request.conversation),
            nonce: pending.request.nonce,
            payload: storage::Payload(codec::encode(&pending.request).map_err(|e| e.to_string())?),
            error: pending
                .error
                .as_ref()
                .map(|error| error.chars().take(1024).collect()),
        }))
        .await?;
        Ok(())
    }

    pub async fn pending(
        &mut self,
        after: i64,
    ) -> Result<Vec<(i64, super::PendingMessage)>, String> {
        match self
            .execute(Command::PendingList { after, limit: 16 })
            .await?
        {
            Completion::Pending(rows) => rows
                .into_iter()
                .map(|(id, row)| {
                    let request: super::SendMessage =
                        codec::decode(&row.payload.0).map_err(|e| e.to_string())?;
                    if storage_conversation(request.conversation) != row.conversation
                        || request.nonce != row.nonce
                    {
                        return Err("pending request metadata mismatch".into());
                    }
                    Ok((
                        id,
                        super::PendingMessage {
                            request,
                            error: row.error,
                        },
                    ))
                })
                .collect(),
            _ => Err("cache did not return pending page".into()),
        }
    }

    pub async fn promote(&mut self, ack: &super::SendAck) -> Result<(), String> {
        self.execute(Command::PendingAck {
            conversation: storage_conversation(ack.conversation),
            nonce: ack.nonce,
            message: encode(&ack.message)?,
        })
        .await?;
        Ok(())
    }

    pub async fn shutdown(&mut self) -> Result<(), String> {
        self.execute(Command::Flush).await?;
        self.execute(Command::Shutdown).await?;
        Ok(())
    }
}

impl super::storage::MessageStorage for Cache {
    type RecoveryCursor = i64;

    async fn before(&mut self, request: super::Before) -> Result<Vec<MessageDto>, String> {
        Cache::before(self, request.conversation, request.cursor)
            .await?
            .into_iter()
            .map(decode)
            .collect()
    }

    async fn after(&mut self, request: super::After) -> Result<Vec<MessageDto>, String> {
        Cache::after(self, request.conversation, Some(request.cursor))
            .await?
            .into_iter()
            .map(decode)
            .collect()
    }

    async fn write(
        &mut self,
        conversation: ConversationId,
        messages: &[MessageDto],
        _insert_only: bool,
    ) -> Result<(), String> {
        // Native L3 has an exclusive worker; generation cannot race another writer.
        Cache::write(
            self,
            conversation,
            messages.iter().map(encode).collect::<Result<Vec<_>, _>>()?,
        )
        .await
    }

    async fn put_pending(&mut self, pending: &super::PendingMessage) -> Result<(), String> {
        Cache::put_pending(self, pending).await
    }

    async fn pending(&mut self, after: &i64) -> Result<(Vec<super::PendingMessage>, i64), String> {
        let rows = Cache::pending(self, *after).await?;
        let cursor = rows.last().map_or(*after, |(id, _)| *id);
        Ok((
            rows.into_iter().map(|(_, pending)| pending).collect(),
            cursor,
        ))
    }

    async fn promote(&mut self, ack: &super::SendAck) -> Result<(), String> {
        Cache::promote(self, ack).await
    }

    async fn accept(&mut self, request: &super::SendMessage) -> Result<super::SendAck, String> {
        let payload = codec::encode(&request.message).map_err(|e| e.to_string())?;
        let message = Cache::accept(self, request.conversation, request.nonce, payload).await?;
        Ok(super::SendAck {
            conversation: request.conversation,
            nonce: request.nonce,
            message: decode(message)?,
        })
    }

    async fn shutdown(&mut self) -> Result<(), String> {
        Cache::shutdown(self).await
    }
}

pub(crate) fn storage_conversation(id: ConversationId) -> storage::ConversationId {
    match id {
        ConversationId::Chat(id) => storage::ConversationId::Chat(id),
        ConversationId::Channel {
            server_id,
            channel_id,
        } => storage::ConversationId::Channel {
            server_id,
            channel_id,
        },
    }
}

pub(crate) fn encode(dto: &MessageDto) -> Result<storage::StoredMessage, String> {
    Ok(storage::StoredMessage {
        id: dto.message.id,
        sequence: storage::Sequence(dto.sequence),
        revision: storage::Revision(dto.revision),
        tombstone: storage::Tombstone(0),
        payload_version: storage::PayloadVersion(PAYLOAD_VERSION),
        payload: codec::to_bytes(dto).map_err(|e| e.to_string())?,
    })
}

pub(crate) fn decode(row: storage::StoredMessage) -> Result<MessageDto, String> {
    if row.payload_version.0 == 2 && row.tombstone.0 == 0 {
        let (nonce, body): (
            lib_protocol::identifiers::MessageId,
            lib_protocol::bytes::Bytes,
        ) = codec::decode(&row.payload).map_err(|e| e.to_string())?;
        let mut message: super::domain::ChatMessageItem =
            codec::decode(&body).map_err(|e| e.to_string())?;
        message.id = row.id;
        return Ok(MessageDto {
            nonce: Some(nonce),
            version: PAYLOAD_VERSION,
            sequence: row.sequence.0,
            revision: row.revision.0,
            message,
        });
    }
    if row.payload_version.0 != PAYLOAD_VERSION || row.tombstone.0 != 0 {
        return Err("unsupported message payload version or tombstone".into());
    }
    let dto: MessageDto = codec::decode(row.payload.as_ref()).map_err(|e| e.to_string())?;
    if dto.version != PAYLOAD_VERSION
        || dto.sequence != row.sequence.0
        || dto.revision != row.revision.0
        || dto.message.id != row.id
    {
        return Err("message payload metadata mismatch".into());
    }
    Ok(dto)
}
