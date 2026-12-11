//! Domain persistence boundary and policy shared by native and browser drivers.
use super::{
    After, Before, ConversationId, MessageDto, MessageServer, PAGE_SIZE, PAYLOAD_VERSION, Page,
    PendingMessage, SendAck, SendMessage,
};
use lib_protocol::identifiers::IdUuid;
use lib_utils::runtime::MaybeSend;
use std::future::Future;

/// Эмуляция сетевой задержки fake-сервера (мс): `VOXY_MESSAGE_SERVER_LATENCY_MS`, иначе 150.
/// Читается один раз на запуск; hit-путь истории её не платит.
pub(crate) fn network_latency_ms() -> u64 {
    static LATENCY: std::sync::LazyLock<u64> = std::sync::LazyLock::new(|| {
        std::env::var("SERVER_LATENCY_MS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(150)
    });
    *LATENCY
}

pub(crate) trait MessageStorage: MaybeSend {
    type RecoveryCursor: Default + MaybeSend;

    fn before(
        &mut self,
        request: Before,
    ) -> impl Future<Output = Result<Vec<MessageDto>, String>> + MaybeSend;
    /// Ascending page strictly newer than `request.cursor`, at most `PAGE_SIZE` rows.
    fn after(
        &mut self,
        request: After,
    ) -> impl Future<Output = Result<Vec<MessageDto>, String>> + MaybeSend;
    fn write(
        &mut self,
        conversation: ConversationId,
        messages: &[MessageDto],
        insert_only: bool,
    ) -> impl Future<Output = Result<(), String>> + MaybeSend;
    fn put_pending(
        &mut self,
        pending: &PendingMessage,
    ) -> impl Future<Output = Result<(), String>> + MaybeSend;
    fn pending(
        &mut self,
        after: &Self::RecoveryCursor,
    ) -> impl Future<Output = Result<(Vec<PendingMessage>, Self::RecoveryCursor), String>> + MaybeSend;
    /// Atomically store the canonical message and remove its pending intent.
    fn promote(&mut self, ack: &SendAck) -> impl Future<Output = Result<(), String>> + MaybeSend;
    /// Atomically allocate an identity/sequence, deduplicating by nonce and body.
    fn accept(
        &mut self,
        request: &SendMessage,
    ) -> impl Future<Output = Result<SendAck, String>> + MaybeSend;
    fn shutdown(&mut self) -> impl Future<Output = Result<(), String>> + MaybeSend;
}

/// The caller persists intent and emits Persisted before entering this operation.
/// The owned server request is copied because validation and durable failures need
/// the original body even after the transport has consumed its request.
pub(crate) async fn send<C: MessageStorage>(
    client: &mut C,
    request: SendMessage,
    remote: impl Future<Output = Result<SendAck, String>>,
) -> Result<SendAck, String> {
    let result: Result<SendAck, String> = async {
        let mut ack = remote.await?;
        validate_ack(&request, &mut ack)?;
        client.promote(&ack).await?;
        Ok(ack)
    }
    .await;
    if let Err(error) = &result {
        let failed = PendingMessage {
            request,
            error: Some(error.to_owned()),
        };
        if let Err(persist_error) = client.put_pending(&failed).await {
            return Err(format!("{error}; persisting failure: {persist_error}"));
        }
    }
    result
}

fn validate_ack(request: &SendMessage, ack: &mut SendAck) -> Result<(), String> {
    if ack.conversation != request.conversation
        || ack.nonce != request.nonce
        || ack.message.nonce != Some(request.nonce)
        || ack.message.sequence <= 0
        || ack.message.revision <= 0
        || ack.message.version != PAYLOAD_VERSION
    {
        return Err("invalid send acknowledgement".into());
    }
    if ack
        .message
        .message
        .id
        .as_bytes()
        .iter()
        .all(|byte| *byte == 0)
    {
        return Err("invalid canonical message identity".into());
    }
    // Only identity is server-assigned; submitted content must survive unchanged.
    let canonical_id = ack.message.message.id;
    ack.message.message.id = request.message.id;
    let matches = serde_json::to_vec(&ack.message.message).map_err(|e| e.to_string())?
        == serde_json::to_vec(&request.message).map_err(|e| e.to_string())?;
    ack.message.message.id = canonical_id;
    if !matches {
        return Err("send acknowledgement content mismatch".into());
    }
    Ok(())
}

pub(crate) async fn load<C: MessageStorage, S: MessageServer>(
    client: &mut C,
    server: &mut S,
    request: Before,
) -> Result<Page, String> {
    if request.cursor.is_some_and(|cursor| cursor.sequence <= 0) {
        return Err("cursor outside fake server history".into());
    }
    let cached = client.before(request).await?;
    let end = request.cursor.map_or_else(
        || cached.last().map_or(1, |m| m.sequence.saturating_add(1)),
        |c| c.sequence,
    );
    let start = (end - i64::from(PAGE_SIZE)).max(1);
    let complete = cached.len() == (end - start) as usize
        && cached
            .iter()
            .enumerate()
            .all(|(i, m)| m.sequence == start + i as i64);
    if complete && request.cursor.is_some() {
        return Ok(Page {
            messages: cached,
            has_older: start > 1,
            has_newer: true,
        });
    }
    let page = match server.before(request).await {
        Ok(page) => page,
        // Latest revalidates but remains usable offline with complete coverage.
        Err(_) if request.cursor.is_none() && complete && !cached.is_empty() => {
            return Ok(Page {
                messages: cached,
                has_older: start > 1,
                has_newer: false,
            });
        }
        Err(error) => return Err(error),
    };
    validate_page(request, &page)?;
    if !page.messages.is_empty() {
        client
            .write(request.conversation, &page.messages, false)
            .await?;
    }
    Ok(page)
}

pub(crate) fn validate_page(request: Before, page: &Page) -> Result<(), String> {
    let end = request.cursor.map_or(i64::MAX, |c| c.sequence);
    if page.messages.len() > PAGE_SIZE as usize
        || page.messages.iter().any(|m| {
            m.sequence <= 0 || m.sequence >= end || m.version != PAYLOAD_VERSION || m.revision <= 0
        })
        || page
            .messages
            .windows(2)
            .any(|w| w[0].sequence >= w[1].sequence)
    {
        return Err("invalid server history page".into());
    }
    Ok(())
}

/// Fake L3 history generation is policy too; adapters retain transaction semantics.
pub(crate) async fn history<C: MessageStorage>(
    cache: &mut C,
    request: Before,
) -> Result<Page, String> {
    use super::generator::{SimpleRng, mock_message};
    use super::{Cursor, LATEST_SEQUENCE};
    use lib_protocol::identifiers::MessageId;
    if request.cursor.is_some_and(|c| c.sequence <= 0) {
        return Err("invalid history cursor".into());
    }
    let existing = cache.before(request).await?;
    let end = match request.cursor {
        Some(cursor) => cursor.sequence,
        None => existing
            .last()
            .map_or(LATEST_SEQUENCE, |m| m.sequence.max(LATEST_SEQUENCE))
            .checked_add(1)
            .ok_or("sequence exhausted")?,
    };
    let start = (end - i64::from(PAGE_SIZE)).max(1);
    let complete = existing.len() == (end - start) as usize
        && existing
            .iter()
            .enumerate()
            .all(|(i, m)| m.sequence == start + i as i64);
    if complete && request.cursor.is_some() {
        return Ok(Page {
            messages: existing,
            has_older: start > 1,
            has_newer: true,
        });
    }
    let mut generated = Vec::new();
    let mut rng = SimpleRng::new();
    for sequence in start..end {
        if sequence > LATEST_SEQUENCE || existing.iter().any(|m| m.sequence == sequence) {
            continue;
        }
        generated.push(MessageDto {
            nonce: None,
            version: PAYLOAD_VERSION,
            sequence,
            revision: 1,
            message: mock_message(
                &mut rng,
                MessageId::new_v4(),
                matches!(request.conversation, ConversationId::Channel { .. }),
            ),
        });
    }
    if !generated.is_empty() {
        cache.write(request.conversation, &generated, true).await?;
    }
    // Read committed winners, including inserts from concurrent browser tabs.
    let resolved = Before {
        cursor: Some(Cursor {
            sequence: end,
            id: MessageId::nil(),
        }),
        ..request
    };
    let messages = cache.before(resolved).await?;
    if messages.len() != (end - start) as usize
        || !messages
            .iter()
            .enumerate()
            .all(|(i, m)| m.sequence == start + i as i64)
    {
        return Err("incomplete committed server range".into());
    }
    Ok(Page {
        messages,
        has_older: start > 1,
        has_newer: request.cursor.is_some(),
    })
}

/// Страница новее курсора: сначала из кэша (полная плотная страница), иначе у сервера.
/// Полная страница из кэша отвечает `has_newer = true`: конец истории выяснится на следующей,
/// короткой странице, которую сервер подтвердит сам.
pub(crate) async fn load_after<C: MessageStorage, S: MessageServer>(
    client: &mut C,
    server: &mut S,
    request: After,
) -> Result<Page, String> {
    if request.cursor.sequence <= 0 {
        return Err("cursor outside fake server history".into());
    }
    let cached = client.after(request).await?;
    let start = request.cursor.sequence.saturating_add(1);
    let complete = cached.len() == PAGE_SIZE as usize
        && cached
            .iter()
            .enumerate()
            .all(|(i, m)| m.sequence == start + i as i64);
    if complete {
        return Ok(Page {
            messages: cached,
            has_older: true,
            has_newer: true,
        });
    }
    let page = server.after(request).await?;
    validate_after_page(request, &page)?;
    if !page.messages.is_empty() {
        client
            .write(request.conversation, &page.messages, false)
            .await?;
    }
    Ok(page)
}

pub(crate) fn validate_after_page(request: After, page: &Page) -> Result<(), String> {
    let floor = request.cursor.sequence;
    if page.messages.len() > PAGE_SIZE as usize
        || page
            .messages
            .iter()
            .any(|m| m.sequence <= floor || m.version != PAYLOAD_VERSION || m.revision <= 0)
        || page
            .messages
            .windows(2)
            .any(|w| w[0].sequence >= w[1].sequence)
    {
        return Err("invalid server history page".into());
    }
    Ok(())
}

/// Fake L3: страница новее курсора. История плотная до `LATEST_SEQUENCE`, дальше идут
/// отправленные сообщения; недостающее генерируется и сохраняется до ответа.
pub(crate) async fn history_after<C: MessageStorage>(
    cache: &mut C,
    request: After,
) -> Result<Page, String> {
    use super::LATEST_SEQUENCE;
    use super::generator::{SimpleRng, mock_message};
    use lib_protocol::identifiers::MessageId;
    if request.cursor.sequence <= 0 {
        return Err("invalid history cursor".into());
    }
    let latest_rows = cache
        .before(Before {
            conversation: request.conversation,
            cursor: None,
        })
        .await?;
    let latest = latest_rows
        .last()
        .map_or(LATEST_SEQUENCE, |m| m.sequence.max(LATEST_SEQUENCE));
    let start = request.cursor.sequence.saturating_add(1);
    if start > latest {
        return Ok(Page {
            messages: Vec::new(),
            has_older: true,
            has_newer: false,
        });
    }
    let end = (start + i64::from(PAGE_SIZE)).min(latest + 1);
    let existing = cache.after(request).await?;
    let complete = existing.len() == (end - start) as usize
        && existing
            .iter()
            .enumerate()
            .all(|(i, m)| m.sequence == start + i as i64);
    if complete {
        return Ok(Page {
            messages: existing,
            has_older: true,
            has_newer: end <= latest,
        });
    }
    let mut generated = Vec::new();
    let mut rng = SimpleRng::new();
    for sequence in start..end {
        if sequence > LATEST_SEQUENCE || existing.iter().any(|m| m.sequence == sequence) {
            continue;
        }
        generated.push(MessageDto {
            nonce: None,
            version: PAYLOAD_VERSION,
            sequence,
            revision: 1,
            message: mock_message(
                &mut rng,
                MessageId::new_v4(),
                matches!(request.conversation, ConversationId::Channel { .. }),
            ),
        });
    }
    if !generated.is_empty() {
        cache.write(request.conversation, &generated, true).await?;
    }
    // Читаем зафиксированное, включая вставки из параллельных вкладок.
    let messages: Vec<MessageDto> = cache
        .after(request)
        .await?
        .into_iter()
        .filter(|m| m.sequence < end)
        .collect();
    if messages.len() != (end - start) as usize
        || !messages
            .iter()
            .enumerate()
            .all(|(i, m)| m.sequence == start + i as i64)
    {
        return Err("incomplete committed server range".into());
    }
    Ok(Page {
        messages,
        has_older: true,
        has_newer: end <= latest,
    })
}
