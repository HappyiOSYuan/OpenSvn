#[tokio::main]
async fn main() {
    std::process::exit(opensvn_core::rpc::run().await)
}
