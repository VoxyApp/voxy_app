use lib_web::{
    auth::{
        client::{parse_query_to_hashmap, AuthClient, AuthConfig},
        Error, Result,
    },
    protocol::Lang,
};
use lib_web::{
    auth::{token::TokenResponse, Prompt},
    protocol::{
        identifiers::{ClientId, IdUuid},
        PermMask,
    },
};
use std::io::stdin;

#[tokio::main]
async fn main() -> Result<()> {
    let config = AuthConfig {
        base_url: "http://localhost:8001".to_string(),
        client_id: ClientId::from_u128(333),
        client_secret: None, // public client
        redirect_uri: "http://localhost:8001/callback".to_string(),
        lang: Lang::Ru,
    };

    let client = AuthClient::new(config);

    // Шаг 1: Получить URL авторизации
    let perms = PermMask::from_bits(
        (1 << 0) | // user-read
        (1 << 1), // user-write
    );

    let perms_hex = perms.to_hex();

    let auth = client.authorize_url(Some(&perms_hex), Prompt::Submit)?;
    let expected_state = auth.state.to_base64();

    println!("=== OAuth 2.0 Authorization ===");
    println!("CSRF token: {}", expected_state);
    println!(
        "Code challenge: {}",
        auth.verifier.to_challenge().to_base64()
    );
    println!("Code verifier: {}", auth.verifier.to_base64());
    println!("\nBrowse to: {}", auth.url);

    println!("\n=== After authorization ===");
    println!("Enter the callback URL:");
    let mut callback = String::new();
    stdin().read_line(&mut callback)?;
    let callback = callback.trim();

    let params = parse_query_to_hashmap(&callback);

    // Validate state parameter
    let received_state = params.get("state").ok_or(Error::MissingStateParameter)?;

    if received_state != &expected_state {
        eprintln!("Error: State parameter mismatch!");
        eprintln!("Expected: {}", expected_state);
        eprintln!("Received: {}", received_state);
        return Ok(());
    }

    println!("✓ State parameter validated");

    let code_str = params.get("code").ok_or(Error::MissingCodeParameter)?;
    println!("Authorization code: {}", code_str); // ← просто строка

    // Шаг 2: Обменять код на токены
    println!("\n=== Token Exchange ===");
    let old_token_response = match client.exchange_code(code_str.clone(), auth.verifier).await {
        Ok(token) => token,
        Err(e) => {
            eprintln!("✗ Token exchange failed: {}", e);
            return Err(e);
        }
    };

    println!("✓ Token exchange successful!");
    debug_token_response(&old_token_response);

    // Шаг 3: Use refresh token
    let new_token_response = client
        .refresh_token(&old_token_response.refresh_token)
        .await
        .expect("Error while refreshing token");

    println!("✓ Refresh token successful!");
    debug_token_response(&new_token_response);

    println!("✓ Refresh token successful!");

    // // Шаг 4. Use old refresh_token
    // let token_response_with_old = client
    //     .refresh_token(&old_token_response.refresh_token)
    //     .await;
    // assert!(token_response_with_old.is_err());
    // println!(
    //     "Error occured in token_response with old: {}",
    //     token_response_with_old.unwrap_err()
    // );

    // // Шаг 5. Use new refresh_token
    // // If used old token, then it possible theft of token,
    // // so newest refresh also invalid, cause session should be killed
    // let token_response_with_new = client
    //     .refresh_token(&new_token_response.refresh_token)
    //     .await;
    // assert!(token_response_with_new.is_err());
    // println!(
    //     "Error occured in token_response with new: {}",
    //     token_response_with_new.unwrap_err()
    // );

    println!("✓ Example successful!");

    Ok(())
}

fn debug_token_response(response: &TokenResponse) {
    println!("{:#?}", response);

    println!("\nAccess Token: {}", response.access_token);
    println!("Refresh Token: {}", response.refresh_token);
    println!("Expires in: {}s", response.expires_in);
    println!("Permissions: {}", response.perms.to_hex());

    // Decode tokens
    let access_token = lib_web::auth::token::Token::from_base64(&response.access_token)
        .expect("Invalid access_token");
    let refresh_token = lib_web::auth::token::Token::from_base64(&response.refresh_token)
        .expect("Invalid refresh_token");

    let access_payload = access_token
        .parse_payload()
        .expect("Unable to parse access_token");
    let refresh_payload = refresh_token
        .parse_payload()
        .expect("Unable to parse refresh_token");

    println!(
        "Decoded access token: \n{:?}\n{:?}",
        access_token, access_payload
    );
    println!(
        "Decoded refresh token: \n{:?}\n{:?}",
        refresh_token, refresh_payload
    );
}
