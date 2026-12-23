mod client;
mod message;
mod server;

pub use {
    client::Client,
    message::Message,
    server::Server,
};

pub fn socket_file_path(server_name: &str) -> String {
    #[cfg(target_os = "android")]
    {
        // Prefer TMPDIR (Termux sets it; normal Linux/proot may too).
        if let Some(tmp) = std::env::var_os("TMPDIR") {
            let mut p = std::path::PathBuf::from(tmp);
            p.push(format!("runtree-server-{server_name}.sock"));
            if let Some(s) = p.to_str() {
                return s.to_string();
            }
        }
        // Termux fallback when TMPDIR is not set.
        let usr_dir = "/data/data/com.termux/files/usr";
        if std::path::Path::new(usr_dir).is_dir() {
            return format!("{}/tmp/runtree-server-{}.sock", usr_dir, server_name);
        }
    }
    format!("{}/runtree-server-{server_name}.sock", std::env::temp_dir().display())
}

pub fn random_server_name() -> String {
    use rand::{distributions::Alphanumeric, Rng};
    let name: String = rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(10)
        .map(char::from)
        .collect();
    name
}
