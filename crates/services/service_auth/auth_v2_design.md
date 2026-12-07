# service_auth v2 — архитектура переработки

Статус: проект (draft). Связанный файл: `manifest.md` (чеклист и порядок работ).
Исходные данные: разбор `service_auth` + `lib_token` + `lib_auth` + `lib_crypto` (ветка `dev`).

## 0. Принципы (неизменяемое ядро)

1. **Зашифрованный state — главный механизм flow.** Параметры запроса приходят один раз (первый `GET /authorize`),
   дальше путешествует только `packed` (AEAD), привязанный к браузеру cookie. Подменить параметры между запросами нельзя.
2. **`perms` — битовая маска, не scope.** Авторизация целиком строится на `PermMask`. Параметр `scope` нужен только для OIDC
   (`openid`, `profile`, `email`, `offline_access`) и управляет только содержимым id_token / выдачей refresh. Он никогда не даёт прав.
3. **Горячий путь без IO.** Проверка access-токена = разбор + Ed25519 verify + локальные кэши. Ни БД, ни Redis на запрос.
4. **Безопасность по умолчанию.** Любая новая возможность выключена, пока политика (клиент/тенант) явно её не разрешила.
5. **Модульность через трейты.** Бизнес-логика не знает про Postgres/Redis/axum. Это даёт быстрые unit-тесты на in-memory
   хранилищах и бенчмарки без сети.
6. **Проекта в проде ещё нет → ломать формат можно.** Версию токенов и state поднимаем сразу, совместимость со старыми не держим.
7. **Данных нет — мигрировать нечего.** Pre-prod: БД пересоздаётся сидом (`RESET_DB` только при `Env::Dev`, BUG-04). Старые колонки (`users.pwd_*`, старый формат токенов/state) удаляются в том же PR, который вводит новую схему. Никаких миграционных скриптов, никакой совместимости форматов (D-08) — «сломать формат» разрешено именно поэтому. Отсутствие каталога `migrations/` в крейте — CI-гейт, а не договорённость.
8. **На запрос — ноль координации между экземплярами.** Горячий путь (verify access) читает только локальное кольцо ключей (`ArcSwap`) и локальный кэш отзыва. Ротация ключей и инвалидация кэшей приходят подпиской — тот же канал, что ARC-06 (NATS / `LISTEN/NOTIFY`), а не синхронным вызовом. `service_kms` в будущем — один из _источников_ ключей и один из _публикаторов_ ротации; протокол между экземплярами от этого не меняется. Единственное общее состояние на запрос — Redis anti-replay (§2.4), и он не участвует в verify access.
9. **Сначала основной путь, расширения — последними, но интерфейсы — сейчас.** Порядок реализации: (1) три первых гранта — `authorization_code` (+PKCE), `refresh`, `client_credentials`; (2) оба типа клиента — приватный и публичный; (3) `id_token` — выдача информации о клиенте без пароля (OIDC; STD-10, фаза 3). Параллельно — отдельная добавка (не приоритетная тройка): `token_id` (jti) в каждом токене для аудита «одно событие — один токен», точечного отзыва и трейсинга «какой сервис с каким токеном ходил» между сервисами (SEC-09, фаза 2b; формат резервирует поле в 2a). Только после основного пути: QR, WebAuthn, QUIC (внутренние сервисы). QR/WebAuthn/QUIC реализуются **последними**, но их точки расширения закладываются сейчас: `Factor` enum-dispatch (§6), `UserStore`/`CredentialStore`, `FlowStore`, канал аудита (§10), пустой `mod quic`/трейт валидации — чтобы подключение не требовало перекапывать приложение. Правило заморозки: новый сценарий сначала появляется как трейт/вариант enum/пустой `mod` с тестом-швом, реализация — отдельным шагом позже. Это и есть «модульность, чёткие шаги, переиспользуемость»: один раз написанный грантовый путь не переписывается под фактор или под QUIC.
10. **Один источник токенов на всё приложение → отказы недопустимы.** Все токены, генерируемые здесь, расходятся по всем сервисам. Поэтому: широкий набор тестов (unit/service/HTTP/property/concurrency/fuzz + бенчмарки) — гейт, а не украшение; аудит-события и метрики идут через подключаемый внешний sink (§10), а не «потом прикрутим»; безопасность и аудит — свойство пути, а не отдельная фаза.

## 1. Слои и модули

```
service_auth/src/
  domain/              чистая логика, без IO, без async
    flow.rs            FlowState, Stage, transition()  ← state-машина authorize
    policy.rs          AuthPolicy: какие факторы нужны, consent, grant'ы
    grant.rs           расчёт perms: requested ∩ client ∩ user ∩ session
    session_rules.rs   решение refresh: Valid / Reuse / Grace / Dead (чистая функция)
    rate_limit.rs      RateLimiter трейт + мем-реализация (транспортно-независимо, 2a) ← основа для http и quic
  factors/             всё, что подтверждает личность
    mod.rs             Factor (enum-dispatch), FactorKind, FactorSet (битмаска)
    password.rs  totp.rs  recovery.rs  webauthn.rs  qr.rs
  store/               контракты хранилищ + реализации
    traits.rs          UserStore ClientStore SessionStore CredentialStore
                       CodeStore FlowStore RevocationStore RateLimiterStore
    pg/  redis/  mem/  (mem — для тестов и бенчей; redis Lua rate-limit — 2b)
  protocol/            OAuth2/OIDC эндпоинты как функции над трейтами
    authorize.rs token.rs revoke.rs introspect.rs userinfo.rs logout.rs discovery.rs
    grants/              основной путь: authcode.rs refresh.rs client_credentials.rs (порядок реализации — принцип 9)
    rate_limit.rs        транспортно-независимый вызов RateLimiter по ключам (§7); HTTP и QUIC дёргают один код
  web/                 только axum-адаптер (заменяемый: HTTP/1.1 → HTTP/2 → HTTP/3 — правка адаптера, не домена): extractors, cookies, headers, шаблоны; `429`/`Retry-After` формируются здесь из `Decision`
  audit/               подключаемый sink (принцип 10): `AuditSink` трейт + nats-реализация + заглушка под внешний сервис логирования; события из §10
  metrics/             экспорт метрик через трейт (`MetricsSink`), не жёсткая привязка к конкретному стеку
  config.rs            типизированный конфиг + validate()
```

Зависимости строго вниз: `web → protocol → domain/factors → store(traits)`; `audit` и `metrics` висят на `domain/protocol` через трейт (без IO в домене). `store::pg|redis` зависят только от `traits`. `web/` — адаптер транспорта: смена HTTP/1.1→HTTP/2/3 или появление QUIC не трогает `protocol/` и `domain/rate_limit.rs`.

Основной путь (принцип 9) живёт в `protocol/grants/` и `domain/{flow,grant,session_rules,rate_limit}` — без единого упоминания `factors/`, `qr`, `webauthn`, `quic` в коде пути. Rate limiter — часть основного пути (2a), не фактор и не QUIC: тот же трейт потребляют HTTP и QUIC. Расширения подключаются вариантами `Factor`/`FlowStore`/`AuditSink`, а не правкой грантового кода.

Библиотеки:

| Крейт                             | Содержимое                                                                                            |
| --------------------------------- | ----------------------------------------------------------------------------------------------------- |
| `lib_crypto`                      | `Secret`, хэши, **StateCrypto v2** (конверт с версией, kid и AAD), `KeyRing`                          |
| `lib_token`                       | бинарные токены **v2** (kid = поколение ключа), `KeyStore` с кольцами, JWT-модуль для id_token + JWKS |
| `lib_auth_types` (из `lib_auth`)  | типы протокола, ошибки, без reqwest                                                                   |
| `lib_auth_client` (из `lib_auth`) | `AuthClient`, за feature `client`                                                                     |

## 2. Зашифрованный state v2

### 2.1 Конверт

```
[ ver:1 ][ kid:1 ][ nonce:12 ][ ciphertext ][ tag:16 ]      → base64url
AAD = domain || tenant_id || ver      domain ∈ { "flow/v2", "code/v2" }
```

- `domain` в AAD: блоб одного типа нельзя подсунуть вместо другого.
- `kid` выбирает ключ из кольца (текущий + предыдущие) → ротация без обрыва живых flow (TTL 5 мин).
- Ключи читаются из файла/секрет-хранилища, нулевой ключ запрещён, длина и энтропия проверяются при старте.

### 2.2 FlowState (то, что едет в `packed`)

```rust
pub struct FlowState {
    pub v: u8,
    pub flow_id: [u8; 16],            // ключ для серверных счётчиков и anti-replay
    pub step_seq: u32,                // растёт на каждом переходе
    // --- запрос клиента (фиксируется один раз) ---
    pub tenant: TenantId,
    pub client: ClientId,
    pub redirect_uri: RedirectUri,
    pub client_state: OpaqueState,    // до 128 байт, как прислал клиент
    pub code_challenge: CodeChallenge,
    pub requested_perms: Option<PermMask>,
    pub oidc: Option<OidcRequest>,    // nonce, scope-флаги, max_age, acr_values
    pub prompt: Prompt,
    // --- прогресс ---
    pub stage: Stage,                 // Identify | Challenge(FactorKind) | Consent | Issue
    pub user: Option<UserId>,         // появляется после первого фактора, tmp-токен больше не нужен
    pub required: FactorSet,          // что политика требует
    pub done: FactorSet,              // что пройдено
    pub amr: AmrMask,                 // pwd | otp | hwk | qr | ...
    pub auth_time: i64,
    pub consent: Option<PermMask>,
    // --- безопасность ---
    pub exp: i64,
    pub cookie_hash: Sha256Hash,
    pub rnd: [u8; 16],
}
```

### 2.3 Переходы — чистая функция

```rust
fn transition(state: &FlowState, ev: FlowEvent, policy: &AuthPolicy, facts: &UserFacts)
    -> Result<(FlowState, Effect), FlowError>;
```

`FlowEvent`: `Started`, `FactorPassed(kind)`, `FactorFailed(kind)`, `ConsentGiven(mask)`, `ConsentDenied`, `Resume`.
`Effect`: `Redirect(Page)`, `IssueCode{..}`, `ErrorRedirect{..}`. IO делает вызывающий слой.
Вся таблица переходов тестируется без БД, в том числе исчерпывающе (property-тесты по всем комбинациям `prompt × required × done × consent`).

### 2.4 Anti-replay и счётчики попыток (мягкое отступление от «полностью stateless»)

Чисто stateless state нельзя защитить от повтора старого блоба: счётчик попыток TOTP внутри блоба обнуляется повтором.
Решение с минимумом серверного состояния:

- `FlowStore` (Redis): ключ `flow:{tenant}:{flow_id}` → `{ step_seq, attempts{factor} }`, TTL = TTL flow (5 мин).
- Шаги, где участвует фактор (`Challenge`), выполняются как CAS: блоб принимается, только если `state.step_seq == stored.step_seq`;
  после перехода `stored.step_seq += 1`. Старые блобы мертвы, перебор кодов ограничен серверным счётчиком.
- Шаги `Identify`/`Consent` без факторов работают в режиме stateless-lite (без Redis) — флаг `flow.strict_replay` в конфиге.
- Redis недоступен → шаги с факторами **fail-closed**. Fail-closed = HTTP-ответ, а не спин: на шаге `Challenge` при недоступном Redis возвращается `interaction_required` (страница ошибки с `Retry-After`), flow умирает, повторный `/authorize` начинает заново. `Identify`/`Consent` (stateless-lite) при недоступном Redis продолжают работать, если `flow.strict_replay = false`.

Горячий путь токенов (проверка access) от этого не зависит.

### 2.5 Привязка и «не светим параметры»

- `cookie_hash` (как сейчас) + необязательная привязка к хэшу User-Agent (`flow.bind_ua`).
- Параметры живут в URL только на первом `GET /authorize`. Дальше `/login?packed=…`, `/authorize/continue?packed=…`:
  блоб без cookie бесполезен, живёт ≤ 5 мин, мёртв после следующего шага (п. 2.4).
- Заголовки: `Referrer-Policy: no-referrer`, `Cache-Control: no-store` на всех flow-страницах.
- Опционально (этап 3): PAR (RFC 9126) — клиент заранее кладёт параметры POST'ом, в браузер идёт только `request_uri`,
  тогда даже первый запрос чистый. Не ломает модель шифрованного state.
- Опционально: `history.replaceState` на странице логина, чтобы убрать `packed` из адресной строки (форма несёт его в hidden-поле).

## 3. Сессии: два разных объекта

Сейчас `sessions` смешивает две вещи. Разделяем колонкой `kind`:

| kind      | Что это                         | Живёт в             | Для чего                                         |
| --------- | ------------------------------- | ------------------- | ------------------------------------------------ |
| `browser` | SSO-сессия на самом IdP         | cookie `__Host-sid` | `prompt=none`, повторный вход без пароля, logout |
| `grant`   | выданный клиенту refresh-доступ | refresh-токен       | ротация refresh, revoke по клиенту               |

`grant` ссылается на `browser` через `parent_id` → logout браузера отзывает все дочерние grant'ы.

Изменения таблицы `sessions`:

```sql
ALTER TABLE sessions
  ADD COLUMN kind              SMALLINT NOT NULL DEFAULT 1,        -- 0 browser, 1 grant
  ADD COLUMN parent_id         UUID,
  ADD COLUMN prev_refresh_hash BYTEA,                              -- grace-окно ротации
  ADD COLUMN prev_valid_until  TIMESTAMPTZ,
  ADD COLUMN auth_time         TIMESTAMPTZ NOT NULL DEFAULT now(),
  ADD COLUMN amr               INT NOT NULL DEFAULT 0,             -- методы входа
  ADD COLUMN device_label      TEXT;                                -- ip_address/user_agent уже есть
```

Ротация refresh — один CAS-запрос (проигранная гонка попадает в grace-окно 20 с, настоящий reuse → revoke ветки):

```sql
UPDATE sessions SET
  prev_refresh_hash = refresh_hash, prev_valid_until = now() + interval '20 seconds',
  refresh_hash = $new, rotation_count = rotation_count + 1,
  expires_at = $exp, last_activity = now(), perms = $perms, flags = $flags,
  trust_level = $trust, region = $region
WHERE tenant_id = $t AND id = $id AND refresh_hash = $old AND NOT is_revoked AND expires_at > now()
RETURNING rotation_count;
```

Различие «grace» и «reuse» — явное правило, иначе T-TOK-06/07 реализуются двумя разными способами:

| Ситуация                                                                                          | Условие                                                 | Результат                                                 |
| ------------------------------------------------------------------------------------------------- | ------------------------------------------------------- | --------------------------------------------------------- |
| Параллельный refresh: второй запрос пришёл, пока первый ещё в grace (20 с), тот же `refresh_hash` | `prev_refresh_hash = $old` и `prev_valid_until > now()` | тот же новый токен, сессия жива (T-TOK-07)                |
| Повтор старого токена вне grace / другим запросом                                                 | `refresh_hash` не совпал, в grace не попал              | `invalid_grant` + `is_revoked = true` на ветке (T-TOK-06) |
| Повтор токена, уже обменянного в grace                                                            | `rotation_count` вырос, hash не в grace                 | revoke ветки                                              |

Отзыв access-токенов: `RevocationStore` хранит `revoked_sid` с TTL = время жизни access.
Проверка — **локальный кэш** (`ArcSwap<HashSet>`), обновляется подпиской (NATS/Redis pub-sub) → O(1), без сетевого вызова на запрос.

## 4. Токены v2

Внутренний формат остаётся бинарным (быстро, компактно):

```
[ver=2|type|alg|kid|flags][msgpack payload][ed25519 sig]
```

`flags` (байт-маска свойств самого токена; не тип/алгоритм — те в отдельных байтах; и не конверт state §2.1 — у того свой `ver`):

| бит | маска  | свойство                                                  |
| --- | ------ | --------------------------------------------------------- |
| 0   | `0x01` | `has_token_id` — в payload лежит `token_id` (jti, SEC-09) |
| 1   | `0x02` | `has_auth_time` — в payload есть `auth_time` (SEC-06)     |
| 2   | `0x04` | `has_amr` — в payload есть `amr` (SEC-06)                 |
| 3   | `0x08` | `has_level` — в payload есть `level` (SEC-06)             |
| 4   | `0x10` | `has_sid` — в payload есть `sid` (отзыв по сессии)        |
| 5-7 | `0xE0` | **зарезервированы, должны быть 0 при подписи**            |

Правила (фиксируются сейчас, чтобы код 2a не гадал):

- энкодер ставит только определённые биты (0-4), биты 5-7 всегда 0;
- декодер **игнорирует** незнакомые биты (толерантность вперёд), но `has_token_id=1` при отсутствии `token_id` в msgpack → отказ (не «нет jti», а подделка) — T-SEC-18 это уже покрывает;
- наличие бита — подсказка горячему пути «не парсить `token_id` из msgpack, когда бит 0 = 0» (бюджет §9 ≤60 мкс); отсутствие бита ≠ ошибка для старого формата — но старого формата нет (D-08), так что «бит=0 и поля нет» для v2 норма;
- версия токена — `ver=2` (первый байт), смена раскладки флагов = смена `ver`, не переиспользование битов под другое значение (иначе «перекапываем всё приложение» — принцип 9).

- **kid = поколение ключа**, вид токена задаётся `type`. `KeyStore` = `HashMap<PayloadType, KeyRing>`,
  в кольце один `current` (подпись) и N `previous` (только проверка). Ротация без простоя.
- Проверка по `verify_strict`; привязка «ключ ↔ тип payload» (токен типа Access проверяется только ключами Access).
- Допуск часов `leeway` (по умолчанию 10 с) для `iat`.
- В `AccessPayload` добавляются: `sid` (id grant-сессии), `auth_time`, `amr`, `level` (достигнутый уровень аутентификации).
  Это нужно для step-up и для отзыва по сессии. Маска `perm_mask` остаётся основным носителем прав.
- **`token_id` (jti, добавка к основному пути — не путать с id_token).** Стабильный уникальный идентификатор токена, кладётся в payload каждого access/refresh/id_token из той же фабрики, что `kid`. Нужен для аудита (одно событие — один токен), точечного отзыва по `token_id` (не только по `sid`), и трейсинга «какой сервис с каким токеном ходил» между сервисами. Формат v2 резервирует поле сейчас (флаг в `flags` + место в msgpack), реализация — фаза 2b (SEC-09). Отдельно от него `id_token` (OIDC, «информация о клиенте без пароля») — приоритетный пункт 3 принципа 9, живёт в фазе 3 (STD-10). Тест: T-SEC-18 (два токена одной сессии имеют разные `token_id`; отзыв по `token_id` не трогает соседний; `token_id` в аудите).
- Ключи проверки по `kid` лежат в плоском массиве (без хэширования) → verify без аллокаций.

**ID token** — отдельный JWT (EdDSA, RFC 8037), потому что его читают сторонние клиенты:
claims `iss, sub, aud, exp, iat, auth_time, nonce, amr, acr` + данные по `UserDataMask`. Публикуется `/.well-known/jwks.json`
и `/.well-known/openid-configuration`. Выдаётся только при `scope=openid` и если клиент разрешил `id_token`.

**Ключевой провайдер и ротация (не «ключи из файла»).**

- `KeySource` — трейт источника ключей (реализации: `file`, `env`, `kms` — последняя интерфейс-заглушка, не реализация в v2).
  `KeyStore` владеет кольцом `HashMap<PayloadType, KeyRing>` и **не знает**, откуда взялись ключи.
- При старте: `KeySource::load()` → проверка целостности на месте (SEC-03: public/private совпадают, private без public → ошибка старта, никаких `unwrap`, нулевой/короткий ключ запрещён — BUG-01, права файла 0600 — OPS-01). Пустое кольцо для включённого `PayloadType` → **fail-closed**: сервис не стартует, а не выдаёт «пустые» токены.
- Ротация: событие `KeyRotated{payload_type, kid, ring}` по подписке — тот же канал, что ARC-06 (NATS / `LISTEN/NOTIFY`). Новый `KeyRing` кладётся в кольцо, `current` переключается атомарно (`ArcSwap`), старые поколения живут **минимум TTL access-токена** и верифицируются по `kid` из токена. Ротация **не инвалидирует выданные токены** — свойство, а не надежда (тест T-SEC-16: ротация после выдачи).
- `kid` в бинарном формате v2 остаётся `u8` (бюджет §9, плоский массив без хэша). Правило: `kid` вне диапазона / `None` → отказ сразу; **никогда** «пробуем все ключи кольца» — это и аллокации (ломает бюджет), и оракул для перебора.
- Горячий путь: verify читает `ArcSwap` (копия указателя, без аллокаций) → ≤60 мкс не ломается.
- Бюджет §9 меряется **во время ротации** (два поколения в кольце, verify по предыдущему `kid`), а не только на установившемся кольце — иначе 60 мкс честно меряется на пустом кольце, а расширение ключей приносит аллокацию, которую никто не поймал.

## 5. Модель данных для факторов

```sql
CREATE TABLE user_credentials (
  tenant_id      BIGINT   NOT NULL REFERENCES tenants(id),
  id             UUID     NOT NULL DEFAULT gen_random_uuid(),
  user_id        UUID     NOT NULL,
  kind           SMALLINT NOT NULL,          -- 1 password, 2 totp, 3 webauthn, 4 recovery
  label          TEXT,
  secret         BYTEA,                      -- totp-секрет шифруется AEAD (AAD = tenant|user|id)
  public_data    JSONB,                      -- webauthn: credential_id, cose key, transports, aaguid
  counter        BIGINT   NOT NULL DEFAULT 0,-- webauthn sign_count
  last_used_step BIGINT,                     -- totp: защита от повторного кода
  verified_at    TIMESTAMPTZ,                -- enrollment подтверждён
  last_used_at   TIMESTAMPTZ,
  revoked_at     TIMESTAMPTZ,
  created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (tenant_id, id)
);
CREATE INDEX ON user_credentials (tenant_id, user_id) WHERE revoked_at IS NULL;
CREATE UNIQUE INDEX ON user_credentials ((public_data->>'credential_id')) WHERE kind = 3;
```

Поля политики (добавляем сейчас, чтобы не мигрировать позже):

```sql
ALTER TABLE clients
  ADD COLUMN allowed_grants       SMALLINT NOT NULL DEFAULT 1,  -- бит0 auth_code, бит1 refresh, бит2 client_credentials
  ADD COLUMN auth_method          SMALLINT NOT NULL DEFAULT 0,  -- 0 none(public) 1 secret_post 2 secret_basic
  ADD COLUMN min_amr              INT NOT NULL DEFAULT 0,       -- обязательные методы входа для этого клиента
  ADD COLUMN id_token_enabled     BOOLEAN NOT NULL DEFAULT FALSE,
  ADD COLUMN post_logout_uris     TEXT[] NOT NULL DEFAULT '{}',
  ADD COLUMN access_ttl_sec       INT,                          -- NULL = глобальный
  ADD COLUMN max_session_sec      INT;

ALTER TABLE tenants ADD COLUMN policy JSONB NOT NULL DEFAULT '{}';  -- require_mfa, password rules, rate limits
ALTER TABLE users   ADD COLUMN token_epoch INT NOT NULL DEFAULT 0;  -- «выйти везде»: +1 и новые токены считаются свежими
```

## 6. Факторы

Единый интерфейс, enum-dispatch (без `dyn`, без аллокаций на вызов) — **закладывается сейчас, реализуется последним (принцип 9).** Основной грантовый путь (`protocol/grants/`, `domain/{flow,grant,session_rules}`) не знает про конкретные факторы.

```rust
pub enum Factor { Password(PasswordFactor), Totp(TotpFactor), WebAuthn(WebAuthnFactor), Qr(QrFactor), Recovery(RecoveryFactor) }
```

Реализация порядка: `Password` + `Recovery` нужны для основного пути (фаза 2/4 шаг `Identify`/recovery), TOTP/WebAuthn/QR — последние. Каждый новый фактор = вариант enum + `begin/verify` + тесты-швы (T-FAC-0x), без правки `transition()` грантового кода. QUIC — отдельный `mod`/трейт валидации (Q-03), не внутри `protocol/`.

impl Factor {
async fn begin(&self, cx: &FactorCx<'_>) -> Result<Challenge>; // что показать пользователю
async fn verify(&self, cx: &FactorCx<'_>, input: FactorInput) -> Result<Verified>; // Verified { amr, strength }
}

```

Политика решает, какие факторы нужны: `required = tenant.policy ∪ client.min_amr ∪ user.enrolled_mfa ∪ request.acr_values`.

### 6.1 TOTP (RFC 6238)

- SHA-1 / 6 цифр / 30 с (совместимо с Authenticator-приложениями), окно ±1 шаг.
- Секрет шифруется AEAD в БД. Повтор кода блокируется CAS по `last_used_step`.
- Попытки: серверный счётчик в `FlowStore` + счётчик на пользователя с экспоненциальной паузой.
- Enrollment: генерация секрета → показ QR/otpauth → подтверждение кодом → только тогда `verified_at`.
- Recovery-коды: 10 штук × 80 бит, хранятся хэшем, одноразовые, показываются один раз.

### 6.2 WebAuthn / passkeys

- Крейт `webauthn-rs`, RP ID по домену тенанта, `userVerification = required` для passkey как первого фактора.
- Challenge хранится **на сервере** (Redis, `wa:{flow_id}`, TTL 120 с, одноразовый), потому что клиент не может его подсунуть сам.
- Проверка `sign_count` (обнаружение клонирования), `aaguid`, список transports, имя ключа для UI.
- Два режима: второй фактор (после пароля) и passwordless (passkey сам = identify + MFA, `amr = hwk, user`).
- Enrollment только после step-up (недавний пароль/второй фактор).

### 6.3 Вход по QR (как «Login with phone»)

Два экрана, одна привязка. Секрет QR во фрагменте — не попадает в логи/Referer.

```

Браузер (не залогинен) Сервер (Redis qr:{id}) Телефон (залогинен)

1.  GET /login/qr ─────────────► создать {id, secret_hash, status=pending, flow_id, TTL 120с}
2.  рисует QR: https://auth/qr/{id}#{secret} ← секрет во фрагменте
3.  poll/SSE /login/qr/{id}/wait (cookie __Host-qr_{flow}) 4. сканирует ──► POST /qr/{id}/claim
    status=claimed; в qr:{id} кладётся requester{user_id, display_name, avatar_url}
    (Bearer access + secret) ← из access-токена телефона
4.  wait → claimed, браузер рендерит карточку «кто входит»: аватар, имя, tenant/client, к чему доступ 6. приложение из qr:{id} получает контекст:
    tenant, client, redirect_uri, requested_perms,
    device/IP браузера → карточка «что и где, что разрешается»
5.  пользователь сверяет карточки, жмёт кнопку ─► POST /qr/{id}/approve
6.  wait → approved{user, session_info} ◄─── status=approved; приложение пишет «вход успешен»
7.  браузер показывает кто вошёл и конкретную информацию: имя, аватар, amr, устройство, время
8.  FlowEvent::FactorPassed(Qr) → дальше как обычно (consent / code)

```

Порядок подтверждения (проверяемое правило, не UX-пожелание):

- `approve` принимается только при `status = claimed` (не `pending`) — браузер уже показал карточку «кто входит» до нажатия кнопки. `approve` на `pending` → отказ, аудит `qr_rejected`.
- `claim` принимается только с cookie привязки браузера (`__Host-qr_{flow}`) — телефон не может «принять» QR, который никто не открывал.
- Терминальные состояния: `consumed` (approve принят), `expired` (TTL 120 с, Redis TTL удаляет `qr:{id}` сам — отдельного GC нет), `rejected` (approve без claim, повторный claim, чужой браузер).
- После `approve` приложение получает `session_info` (amr, device, время) — это и есть «вход успешен» на телефоне; браузер получает ту же карточку через `wait`.

Защиты: одноразовость и короткий TTL; привязка к браузеру, который показал QR (cookie); **сверка карточек** против фишинга «чужой QR на поддельной странице» — браузер показывает личность, которую подделать нельзя (она из access-токена телефона), приложение показывает контекст, который подделать нельзя (он из серверного `qr:{id}`, не из QR-картинки); телефон обязан иметь свежий access; QR даёт `amr = qr` и не заменяет второй фактор там, где политика требует `min_amr` выше; все claim/approve/reject — аудит (`qr_claimed`, `qr_approved`, `qr_rejected`).

## 7. Защита от перебора (rate limiting) — транспортно-независимая, закладывается в 2a

Rate limiter — **не** часть HTTP. Это доменный трейт + реализация, которую с одинаковым контрактом дёргают и HTTP-адаптер (axum, сейчас), и будущий QUIC-мод. Свойство, которое даёт «вынести и переиспользовать для quic и http»: транспорт (HTTP/1.1 → HTTP/2 → HTTP/3, QUIC) меняется в `web/`-адаптере, логика rate limit — никогда.

- `domain::rate_limit::RateLimiter` трейт: `check(key, budget) -> Decision{allowed, retry_after, remaining}` + `record(key, outcome)`. Чистая функция над ключом и бюджетом, без `&HttpRequest`, без axum-типов, без QUIC-типов.
- Ключи **без транспорта**: `(tenant, ip)`, `(tenant, username_norm)`, `(client_id)` для `/token`, `(user)` для факторов, `(tenant, flow_id)` для шагов с факторами (§2.4). IP/UA нормализация — на стороне транспорта (HTTP берёт из `X-Forwarded-For` за доверенным прокси, QUIC — из своего контекста), в трейт приходит уже `IpAddr`/норма, не сырой заголовок.
- Реализации: `mem::RateLimiter` (для тестов и бенчей, детерминированный — двигается `Clock`, §11) — **в 2a**; Redis-реализация на Lua (token bucket + penalty) — **в 2b** вместе с Redis. Тот же трейт, тот же набор ключей; тест T-RL подтверждает, что mem и Redis дают одинаковое `Decision` на одинаковых входах (контракт не зависит от транспорта и от бэкенда).
- Лимиты из `tenant.policy`; ответы `429` + `Retry-After` формирует транспортный слой по `Decision` (HTTP — axum, QUIC — свой сервер). Домен не знает ни про 429, ни про `Retry-After`.
- Fail-closed: для логина и шагов с факторами Redis недоступен → `Decision::fail_closed` (отказ), не спин; `Identify`/`Consent` — по `flow.strict_replay` (принцип 4, D-09). Fail-closed **не** зависит от транспорта.
- Argon2 в `spawn_blocking` под семафором (ограничение параллелизма) + выравнивание времени при неизвестном пользователе — в домене, не в HTTP.
- HTTP-транспорт остаётся заменяемым: `web/` — тонкий адаптер, не знает про rate-limit логику кроме «вызвать `RateLimiter::check` по ключу». Переход HTTP/1.1 → HTTP/2 или HTTP/3 — правка адаптера и сервера, rate limiter и протокол не трогаются. QUIC (фаза 4-last) — второй потребитель того же трейта, не второй имплементации.
- Выносимость: `RateLimiter` + `mem`-двойник + детерминированный `Clock` — кандидаты в `voxy_common` (там же аллокатор и no-alloc строки), чтобы другие сервисы брали тот же контракт, а не писали свой.

## 8. Стандарты и осознанные отступления

| Область                                                                                                                                           | Статус                                                                                                       |
| ------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| RFC 6749 / OAuth 2.1 (auth code + PKCE S256, refresh с ротацией, client credentials)                                                              | целимся в полное соответствие                                                                                |
| RFC 7636 PKCE                                                                                                                                     | да; verifier/state/nonce — переменной длины по RFC (сейчас фиксированные)                                    |
| RFC 9700 (Security BCP)                                                                                                                           | да: точное совпадение redirect_uri, без implicit, одноразовый code, `iss`-параметр в ответе (RFC 9207)       |
| RFC 7009 revoke, RFC 7662 introspect, RFC 8414 metadata                                                                                           | добавляем                                                                                                    |
| OIDC Core 1.0 (code flow, id_token, userinfo, `prompt`, `max_age`, `nonce`)                                                                       | добавляем; `prompt=consent/select_account` тоже                                                              |
| RFC 9126 PAR                                                                                                                                      | опционально, этап 3                                                                                          |
| RFC 6238 TOTP, WebAuthn L2                                                                                                                        | да                                                                                                           |
| **Отступление:** `perms` вместо `scope`                                                                                                           | осознанное (см. принципы). `scope` принимается только как OIDC-флаги; неизвестные значения → `invalid_scope` |
| **Отступление:** внутренние токены не JWT                                                                                                         | осознанное (скорость/размер). Для внешних клиентов — JWT id_token + JWKS                                     |
| **Отступление:** `X-Tenant-Id`/поддомен как выбор тенанта                                                                                         | оставляем, но заголовок доверяем только за доверенным прокси                                                 |
| **Отступление:** Redis обязателен для шагов с факторами (fail-closed, D-09); Identify/Consent работают без Redis при `flow.strict_replay = false` | осознанное; «режим только БД» в v2 не вводим                                                                 |

### 8.1 Non-goals (замораживает объём v2)

Не делаем в v2: JAR/JARM (RFC 9101), DPoP (RFC 9440), mTLS client auth (RFC 8705), динамическая регистрация клиентов (RFC 7591), `device_code` (RFC 8628 — QR в §6.3 это не device_code, сверка карточек несовместима с device flow), CIBA, `service_kms` как отдельный сервис (в v2: интерфейс `KeySource` + подписка на ротацию + реализации `file`/`env`; KMS-реализация — отдельный ADR после заморозки, протокол ротации фиксирован в §4). PAR — опционально (STD-15), не обязательство.

Conformance-набор (чтобы «Conformance-набор зелёный» в фазе 3 было измеримо): `tests/conformance/` — (1) сценарии T-FLOW/T-TOK манифеста как HTTP-тесты, (2) чеклист OAuth 2.1 §2 + RFC 9700 по строкам таблицы §8, (3) «чужой клиент» — **конкретно: `lib_auth_client` (feature `client`) из этого же репозитория, гоняется против `TestApp` in-process** (без внешней зависимости и без спора «какая библиотека»: клиент уже есть, имя зафиксировано, измеримо с первого дня фазы 3). Если позже заведут отдельную внешнюю библиотеку — это доп. строка, не замена. RFC 8414 — два эндпоинта: `/.well-known/openid-configuration` **и** `/.well-known/oauth-authorization-server`; оба отдают `issuer` из конфига, не из запроса.

## 9. Производительность

Бюджеты задаются **после** снятия baseline (manifest, фаза 0). Предварительные цели:

| Операция                                         | Цель                                             |
| ------------------------------------------------ | ------------------------------------------------ |
| verify access-токена (разбор + Ed25519 + кольцо) | ≤ 60 мкс, 0 аллокаций сверх `Bytes`              |
| `StateCrypto` pack/unpack (200 Б)                | ≤ 3 мкс                                          |
| `mw_ctx_resolver` целиком                        | ≤ 100 мкс                                        |
| refresh без сетевой задержки БД                  | 1 запрос чтения + 1 CAS (было ≈ 8 round-trip'ов) |
| `/token` authorization_code                      | ≤ 3 запроса к БД + 1 к Redis                     |

Как достигаем: единый SQL для `user + роли → PermMask` (+ кэш ролей тенанта с инвалидацией), проекции вместо полных строк,
`ArcSwap` для кэшей тенантов/клиентов и для кольца ключей (§4), локальная проверка отзыва, никаких `clone()` ключей, `#[instrument]` убираем с горячих функций,
argon2 вне async-потоков, статические ресурсы отдаёт CDN/прокси.

Бюджеты §9 — это порог bench-гейта в REL-02 (регресс >10% = красный), а `bench/baseline.md` — записанная точка отсчёта фазы 0 (гейт манифеста: фаза 2 не стартует, пока файл в git). Если бюджет не уложен — не «потом оптимизируем», а именованный откат в том же PR (для verify: msgpack → фиксированный struct без аллокаций).

## 10. Эксплуатационная часть

- Конфиг типизирован, `Config::validate()` падает на старте: dev-ключи в `Env::Prod`, нулевые/короткие ключи, `http://` issuer, пустые origin'ы.
  Секреты читаются как `*_FILE`. `Debug` конфига скрывает секреты.
- Feature `dev` не включён по умолчанию; `RESET_DB` работает только при `Env::Dev`.
- Аудит-события (`login_ok/fail`, `factor_enrolled`, `refresh_reuse`, `session_revoked`, `qr_claimed`, `qr_approved`, `qr_rejected`, `token_issued{token_id}`, `token_revoked{token_id}`) идут через трейт `AuditSink` (модуль `audit/`): реализация NATS + заглушка под **внешний сервис логирования** (подключается конфигом, `NoopAuditSink` по умолчанию — принцип 4). Событие обязано содержать `token_id` (§4) и `path`, без query и без секретов. Смена sink’а не трогает домен — это и есть «предусмотреть подключение внешнего сервиса логирования».
- Метрики: счётчики по исходам flow (с `token_id`-корреляцией), гистограммы времени `/token`, argon2-очередь, rate-limit hits, ошибки ротации ключей. Экспорт — трейт `MetricsSink` (модуль `metrics/`), не жёсткая привязка к конкретному стеку; внешний стек подключается реализацией, домен не знает про него.
- `/health/live` и `/health/ready` (БД + Redis + ключи загружены — пустое кольцо ключей для включённого PayloadType = not ready, §4).
- Фоновые задачи: очистка просроченных сессий, обновление кэшей, ротация/перечитывание ключей по сигналу подписки (§4), экспорт метрик по расписанию sink’а.
- Dev/CI: `RESET_DB` + сид пересоздают схему и наполняют тестовыми данными — единственный путь данных (принцип 7); в `Env::Prod` сид недоступен (BUG-04). Скриптов миграции в репозитории нет: отсутствие каталога `migrations/` в крейте проверяется CI-гейтом (`find crates -name migrations -type d` → пусто).

## 11. Тестовые швы

- Время: трейт `Clock` (фиксированный и ускоряемый в тестах).
- Случайность: `Rng` инжектируется в фабрики токенов/секретов (детерминированные тесты).
- Хранилища: `mem::*` реализуют те же трейты → быстрые тесты state-машины и протокола без БД.
- **Без сети по умолчанию.** Интеграционные тесты не требуют внешнего Redis/NATS: локальный Redis поднимается **прямо в тесте** (in-memory эмуляция через `mem::*`-эквивалент Redis-команд, тот же трейт `FlowStore`/`RevocationStore`/`RateLimiter`); NATS в тесте не поднимается вообще — `AuditSink` тест-двойник держит ожидаемую очередь событий. **Один источник времени в тесте.** `mem::RateLimiter` и Redis-эмуляция считают по одному инжектируемому `Clock` (не `SystemTime` и не серверное время Redis): тест подаёт один `now`, Redis-эмуляция принимает время параметром (bucket из Lua-скрипта параметризован тем же `now`), поэтому T-RL-01 сравнивает `Decision` с одного такта часов, а не с двух — равенство на границе тайминга честное, а не везение. T-LOG-09/poll тоже по этому `Clock`.
- **Проверка цепочки событий (порядок NATS).** NATS гарантирует порядок публикации → события одного клиента в очереди строго последовательны. Тест: гоняем N сценариев входа (успешных и неуспешных, см. T-LOG ниже), для каждого задаём ожидаемую цепочку аудит-событий (`login_ok`/`login_fail`/`factor_*`/`token_issued`/`token_revoked`/`qr_*`) и после запроса сравниваем фактическую очередь двойника с ожидаемой — целиком, в порядке, без пропусков и без лишних. Расхождение порядка = красный тест, не «потом посмотрим». Это ловит поломки на основном пути: все токены отсюда идут на всё приложение.
- **Вынос в `voxy_common` (отложен до линковки тестовой ветки в main).** `voxy_common` уже существует в другой ветке и несёт задатки под трассировку и прочее (кастомный аллокатор для подсчёта аллокаций, строки без аллокаций); этот документ написан до широкого рефакторинга библиотек и будет доработан после линковки. Порядок переноса сейчас не фиксируется намеренно (иначе документ опишет перенос, которого ещё нет): намерение = `mem`-RateLimiter + `Clock` + `AuditSink`-очередь с ожиданием цепочки + `TestApp` переезжают первыми, владелец переноса — тот, кто делает фазу 2a (`service_auth`); что именно из существующего в другой ветке `voxy_common` (трассировка, аллокатор, no-alloc строки) становится публичным API — решается при линковке, не здесь. Бенч-бюджеты §9 меряются аллокатором из `voxy_common` (0 аллокаций сверх `Bytes` — проверяемо).
- Для интеграции: `TestApp` (axum + cookie jar + helper'ы `authorize()`, `login()`, `confirm()`, `exchange()`); Postgres/Redis — опционально, через `mem::*` по умолчанию.
```
