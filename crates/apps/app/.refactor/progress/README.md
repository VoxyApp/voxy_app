# Реализация критических границ

Исходные документы `.refactor/this/{REFACTOR_PLAN,MESSAGE_STORAGE_PLAN,RATIONALE}.md` зафиксированы и read-only. Эта директория — изменяемый журнал implementation/validation, не новая версия исходного плана.

## Источники и текущий срез

- [MESSAGE_STORAGE_PLAN.md:5–51](../this/MESSAGE_STORAGE_PLAN.md#L5): shared record и независимые panes; shared ownership не отменяет layout.
- [MESSAGE_STORAGE_PLAN.md:88–115](../this/MESSAGE_STORAGE_PLAN.md#L88): async demand, deduplication, revisions, safe updates.
- [MESSAGE_STORAGE_PLAN.md:125–160](../this/MESSAGE_STORAGE_PLAN.md#L125): bounded crossfire и явная backpressure policy.
- [MESSAGE_STORAGE_PLAN.md:197–215](../this/MESSAGE_STORAGE_PLAN.md#L197): incremental implementation, не big bang.
- Дополнительное требование пользователя: переиспользовать существующий `lib_bus`, расширив policy, и покрывать ключевые переходы тестами.

## Baseline

Read-only git status перед началом — без вывода изменений. `deslop-please app --allow .deslop-please.allow --lang rust --json`: существующий один app/screens module-cycle; allowlist не меняется. Старые документы не редактировать. Workspace manifest требует crossfire `3.1.19`; фактически найден установленный resolved source `3.1.20` (semver совместим), API проверяется по нему.

## Порядок

1. Расширить **существующую** шину явной политикой slow/disconnected subscriber, сохранить backward-compatible default. Для надёжных message notifications не drop silently: disconnect slow consumer и заставлять восстановить snapshot после drain/disconnect. Для realtime optional DropNewest — только явно выбранный режим. Это не RAII-unsubscribe API: удаление subscriber receiver и overflow — разные события.
2. Исправить корректность message view updates: старые высоты после edit не должны считаться валидными; несколько views разделяют payload, имеют независимую геометрию.
3. Проверить и покрыть тестами ten-view fanout/updates, стабильные warmed operations и lifecycle шины. Не объявлять десятки тысяч получателей измеренным результатом этой сессии.
4. Продолжать storage/media только после проверок текущего модуля; не добавлять второй message manager или неиспользуемый generic framework ради формального выполнения.

## Что пока НЕ выполнено

Ни новый storage coordinator, ни DB/QUIC adapter пока не созданы. Два запуска subagent были отменены пользователем — media agent не внёс изменений. Эти области не считать готовыми на основании будущих намерений в commentary.

Результаты команд и конкретные изменения будут записываться в `VALIDATION.md` и `CHANGES.md` по мере выполнения. Production edits стартуют после этого журнала. Полная server implementation, durable outbox, CRDT, GPU video и второстепенная косметика не входят в этот срез.
