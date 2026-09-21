use lib_audio::new;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    new::tst().await?;

    Ok(())
}
