fn main() {
    println!("cargo:rerun-if-changed=migrations");
    println!("cargo:rerun-if-changed=.sqlx");
    // The checked repositories use committed metadata, not a developer database.
    // The local fixture runner opts into online checking only to regenerate it.
    println!("cargo:rerun-if-env-changed=VOXY_SQLX_PREPARE");
    if std::env::var_os("VOXY_SQLX_PREPARE").is_none() {
        println!("cargo:rustc-env=SQLX_OFFLINE=true");
    }
}
