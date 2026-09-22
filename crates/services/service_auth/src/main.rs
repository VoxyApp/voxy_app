use lib_protocol::random::{RandomParams, string::RandomStringParams};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("{}", RandomStringParams::oauth2(25).generate());
    println!("{}", RandomStringParams::oauth2(25).generate());
    println!("{}", RandomStringParams::oauth2(25).generate());
    println!("{}", RandomStringParams::oauth2(25).generate());
    println!("{}", RandomStringParams::oauth2(25).generate());

    Ok(())
}
