use lib_auth::{
    Error, Prompt, Result,
    client::{AuthClient, AuthConfig, parse_query_to_hashmap},
    token::{Token, TokenResponse},
};
use lib_protocol::{
    Lang, PermMask,
    identifiers::{ClientId, IdUuid},
};
use lib_token::{Payload, payload::PayloadTrait};
use std::io::stdin;

#[cfg(all(
    target_family = "wasm",
    target_vendor = "unknown",
    target_os = "unknown"
))]
use tokio_with_wasm as tokio;

#[cfg(not(all(
    target_family = "wasm",
    target_vendor = "unknown",
    target_os = "unknown"
)))]
use tokio;

#[tokio::main]
async fn main() -> Result<()> {
    let replay = std::env::var("REPLAY").ok().is_some();

    let client = AuthClient::new(AuthConfig {
        base_url: "http://localhost:8001".to_string(),
        client_id: ClientId::from_u128(333),
        client_secret: None, // public client
        redirect_uri: "http://localhost:8002/callback".to_string(),
        lang: Lang::Ru,
    });

    // ============================================================
    // Step 1: Authorize URL
    // ============================================================
    let perms = PermMask::from_bits((1 << 0) | (1 << 1));

    let auth = client.authorize_url(Some(perms), Prompt::Submit)?;
    let expected_state = auth.state.to_base64();

    println!("=== OAuth 2.1 Authorization ===");
    println!("  state:         {}", expected_state);
    println!("  code verifier: {}", auth.verifier.to_base64());
    println!("\nBrowse to:\n{}\n", auth.url);

    // ============================================================
    // Step 2: Callback
    // ============================================================
    println!("Paste the callback URL:");
    let mut callback = String::new();
    stdin().read_line(&mut callback)?;
    let params = parse_query_to_hashmap(callback.trim());

    // -- State validation (test)
    let received_state = params.get("state").ok_or(Error::MissingStateParameter)?;
    assert_eq!(
        received_state, &expected_state,
        "state mismatch: expected {expected_state}, got {received_state}"
    );
    println!("✓ state validated");

    let code = params.get("code").ok_or(Error::MissingCodeParameter)?;
    println!("✓ code extracted ({} chars)", code.len());

    // ============================================================
    // Step 3: Exchange code
    // ============================================================
    println!("\n=== Token Exchange ===");
    let initial = client
        .exchange_code(code.clone(), auth.verifier)
        .await
        .expect("token exchange failed");
    println!("✓ tokens issued");
    print_tokens("initial", &initial);

    // ============================================================
    // Step 4: Refresh
    // ============================================================
    println!("\n=== Refresh ===");
    let refreshed = client
        .refresh_token(&initial.refresh_token)
        .await
        .expect("refresh failed");
    println!("✓ tokens rotated");
    print_tokens("refreshed", &refreshed);

    // ============================================================
    // Step 5: Replay protection
    // ============================================================

    if replay {
        println!("\n=== Replay protection ===");

        let replay_old = client.refresh_token(&initial.refresh_token).await;
        assert!(
            replay_old.is_err(),
            "replay of OLD refresh token should have failed"
        );
        println!("✓ old refresh rejected: {}", replay_old.unwrap_err());

        let replay_new = client.refresh_token(&refreshed.refresh_token).await;
        assert!(
            replay_new.is_err(),
            "replay of NEW refresh token should have failed (session should be revoked)"
        );
        println!("✓ new refresh rejected: {}", replay_new.unwrap_err());
    }

    println!("\n✅ example successful");
    Ok(())
}

// ============================================================
// Output
// ============================================================

fn print_tokens(label: &str, response: &TokenResponse) {
    println!("\n─── {label} ───");
    println!("  session:    {}", response.session_id);
    println!("  perms:      0x{:x}", response.perms.to_bits());
    println!("  expires_in: {}s", response.expires_in);

    let access = Token::from_base64(&response.access_token).expect("bad access token");
    match access.parse_payload().expect("bad access payload") {
        Payload::Access(p) => {
            println!("  tenant_id:  {}", p.attributes.tenant_id);
            println!("  client_id:  {}", p.client_id);
            println!(
                "  user_id:    {}",
                p.user_id
                    .map(|u| u.to_string())
                    .unwrap_or_else(|| "<none>".into())
            );
            println!("  jti:        {}", p.jti);
            println!("  exp:        {}", fmt_exp_full(p.exp, p.remaining_ttl()));
            println!("b64 access token: {}", &response.access_token);
        }
        _ => println!("  ⚠ access token has wrong payload type"),
    }

    let refresh = Token::from_base64(&response.refresh_token).expect("bad refresh token");
    match refresh.parse_payload().expect("bad refresh payload") {
        Payload::Refresh(p) => {
            println!("  refresh jti: {}", p.jti);
            println!("  refresh exp: {}", fmt_exp_full(p.exp, p.remaining_ttl()));
            println!("b64 refresh token: {}", &response.refresh_token);
        }
        _ => println!("  ⚠ refresh token has wrong payload type"),
    }
}

// ============================================================
// Time helpers
// ============================================================

/// Format `exp` as `unix (HH:MM:SS UTC, in 9m)`.
fn fmt_exp_full(exp: i64, remaining: i64) -> String {
    use chrono::{DateTime, Utc};

    let human = DateTime::<Utc>::from_timestamp(exp, 0)
        .map(|dt| dt.format("%H:%M:%S UTC").to_string())
        .unwrap_or_else(|| "?".into());

    format!("{exp} ({human}, in {})", fmt_ttl(remaining))
}

/// Compact relative TTL: `45s`, `9m`, `3h`, `15d`, `expired`.
fn fmt_ttl(remaining: i64) -> String {
    if remaining < 0 {
        return "expired".into();
    }
    if remaining < 60 {
        return format!("{remaining}s");
    }
    if remaining < 3600 {
        return format!("{}m", remaining / 60);
    }
    if remaining < 86400 {
        return format!("{}h", remaining / 3600);
    }
    format!("{}d", remaining / 86400)
}
