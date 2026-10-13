use lib_audio::bus::new;
use lib_common::runtime::tokio;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    new::tst().await?;

    Ok(())
}
