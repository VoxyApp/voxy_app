use ed25519_dalek::SigningKey;
use std::fs;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all("keys")?;

    let mut seed = [0u8; 32];
    rand::fill(&mut seed);

    let signing_key = SigningKey::from_bytes(&seed);
    let verifying_key = signing_key.verifying_key();

    fs::write("keys/access_token.key", signing_key.to_bytes())?;
    fs::write("keys/access_token.pub", verifying_key.to_bytes())?;

    println!("✅ Keys generated:");
    println!("   keys/access_token.key ({} bytes)", 32);
    println!("   keys/access_token.pub ({} bytes)", 32);

    Ok(())
}

