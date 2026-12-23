fn main() -> std::process::ExitCode {
    if let Some(code) = ssh_manager::askpass_entry() {
        return code;
    }
    ssh_manager::run_from(std::env::args_os().collect())
}
