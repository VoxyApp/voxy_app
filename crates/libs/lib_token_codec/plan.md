Fuzzing перед миграцией криптографического парсера — очень правильное решение. Подпись Ed25519 действительно защищает от подделки данных внешним злоумышленником, но она не спасает от багов в самом декодере на граничных случаях: например, если скомпрометирован или багует сервис-эмитент, если в буфере прилетело переполнение/паника при невалидном MessagePack-теге, или если декодер не проверяет семантические инварианты.

В Rust стандарт индустрии для этого — **`cargo-fuzz`** (на базе `libFuzzer`). Поскольку вы на Windows (а `libFuzzer` полноценно работает только на Linux / WSL2 / macOS из-за AddressSanitizer), самый практичный путь для вас — запускать fuzzing внутри **WSL2 (Debian)**, благо окружение у вас уже есть.

### 1. Что именно нужно фаззить в `lib_token_codec`

Не стоит фаззить только `Token::from_bytes` — он проверяет только первые 5 байт заголовка и отрезает 64 байта подписи, вообще не трогая тело. Нужно сделать **три отдельных fuzz-таргета**:

1. **`fuzz_token_parse`** (вход: `&[u8]`):
* Вызывает `Token::from_bytes(Bytes::copy_from_slice(data))`.
* Если токен распарсился, вызывает `token.parse_payload()`, `token.to_hex()`, `token.to_base64()` и проверяет, что ни один из методов не паникует (даже на мусорном payload внутри валидной обёртки).


2. **`fuzz_payload_direct`** (вход: `&[u8]`):
* Напрямую скармливает сырые байты в `AccessPayload::from_slice(data)`, `RefreshPayload::from_slice(data)`, `IdPayload::from_slice(data)`, `CsrfPayload::from_slice(data)`, `TmpPayload::from_slice(data)` и `Payload::from_slice(data)`.
* Именно здесь фаззер за первые секунды найдёт все кривые теги MessagePack, обрезанные массивы, огромные длины (`bin 32` / `array 32`) и возможные паники при чтении `u128`, `Option<UserId>` или `Secret32`.


3. **`fuzz_roundtrip_structured`** (с использованием крейта `arbitrary`):
* Генерирует валидные структуры (`AccessPayload`, `RefreshPayload`, `Header` и т.д.) со случайными значениями полей (`exp = i64::MIN`, `jti = nil`, мусорные `Flags`), кодирует их в байты, декодирует обратно и проверяет инвариант `decoded == original` и побайтовую стабильность.



---

### 2. Настройка `cargo-fuzz` за 4 шага (в WSL2 / Debian)

В корне воркспейса или прямо внутри `crates/libs/lib_token_codec`:

```bash
# 1. Установка инструмента (нужен nightly-тулчейн)
cargo install cargo-fuzz

# 2. Инициализация папки fuzz/ внутри крейта
cd crates/libs/lib_token_codec
cargo fuzz init

```

Это создаст `crates/libs/lib_token_codec/fuzz/Cargo.toml` и шаблон таргета. В `fuzz/Cargo.toml` добавьте `bytes = "1"` и `lib_protocol` (если нужно), а саму библиотеку подключите с нужными фичами:

```toml
[dependencies]
lib_token_codec = { path = "..", features = ["b64", "json"] }
bytes = "1"

```

---

### 3. Код таргетов

**Таргет 1: `fuzz/fuzz_targets/fuzz_payload.rs**` (самый важный — бьёт напрямую в `lib_codec`):

```rust
#![no_main]
use libfuzzer_sys::fuzz_target;
use lib_token_codec::payload::{
    AccessPayload, CsrfPayload, IdPayload, Payload, PayloadTrait, RefreshPayload, TmpPayload,
};

fuzz_target!(|data: &[u8]| {
    // Ни один из декодеров не должен паниковать ни на каких входных байтах.
    // Допускаются только штатные Ok(...) или Err(...).
    if let Ok(p) = AccessPayload::from_slice(data) {
        let _ = p.validate();
        let _ = p.is_valid_now();
        let encoded = p.to_bytes().expect("valid decoded struct must re-encode");
        let redecoded = AccessPayload::from_bytes(encoded).expect("re-encoded must decode");
        assert_eq!(p, redecoded);
    }

    let _ = RefreshPayload::from_slice(data);
    let _ = IdPayload::from_slice(data);
    let _ = CsrfPayload::from_slice(data);
    let _ = TmpPayload::from_slice(data);
    let _ = Payload::from_slice(data);
});

```

**Таргет 2: `fuzz/fuzz_targets/fuzz_token.rs**` (проверка всей обвязки токена + валидации подписи):

```rust
#![no_main]
use bytes::Bytes;
use libfuzzer_sys::fuzz_target;
use lib_token_codec::Token;

const DUMMY_PUBKEY: [u8; 32] = [1u8; 32];

fuzz_target!(|data: &[u8]| {
    let bytes = Bytes::copy_from_slice(data);

    if let Ok(token) = Token::from_bytes(bytes) {
        let _ = token.verify(&DUMMY_PUBKEY);
        let _ = token.verify_parse(&DUMMY_PUBKEY);
        let _ = token.parse_payload();
        let _ = token.to_hex();
        let _ = token.to_base64();
        let _ = token.to_json();
    }

    if let Ok(s) = std::str::from_utf8(data) {
        let _ = Token::from_hex(s);
        let _ = Token::from_base64(s);
    }
});

```

---

### 4. Прогрев словарём (corpus) и запуск

Чтобы фаззер не тратил первые 10 минут на подбор правильного 5-байтного заголовка (`[1, 1..=5, 1, key_id, flags]`), подложите ему пару валидных токенов в стартовый корпус:

```bash
mkdir -p fuzz/corpus/fuzz_payload fuzz/corpus/fuzz_token
# Можно сгенерировать пару валидных файлов через маленький #[test] с std::fs::write

```

Запуск на всех ядрах (с AddressSanitizer и LeakSanitizer по умолчанию):

```bash
cargo +nightly fuzz run fuzz_payload -- -max_total_time=120 -jobs=$(nproc)
cargo +nightly fuzz run fuzz_token -- -max_total_time=120 -jobs=$(nproc)

```

* **Критерий успеха:** за 2–3 минуты на всех ядрах фаззер прогонит **10–30 миллионов мутаций**, дойдёт до покрытия всех веток `lib_codec::Reader` и не найдёт ни одного `crash-*` / `oom-*` / `timeout-*` артефакта в `fuzz/artifacts/`.
* **Если найдёт падение:** `cargo-fuzz` сохранит минимальный воспроизводящий массив байт в `fuzz/artifacts/<target>/crash-...` и выведет точную команду `cargo +nightly fuzz run fuzz_payload fuzz/artifacts/...` для мгновенной отладки.

*(Примечание: перед запуском в `fuzz/Cargo.toml` убедитесь, что корневой workspace не конфликтует с `fuzz/Cargo.toml` — обычно в `fuzz/Cargo.toml` добавляют пустую секцию `[workspace]`, чтобы Cargo считал его отдельным рабочим пространством.)*
