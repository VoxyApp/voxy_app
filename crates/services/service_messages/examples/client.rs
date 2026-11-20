use lib_common::runtime::tokio;

#[tokio::main]
pub async fn main() -> service_messages::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter("info,lib_transport=debug")
        .init();

    Ok(())
}
