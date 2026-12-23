use console_plugin::{MsgPackSerializer, serve_plugin};
use plugin_git_status::GStatPlugin;

fn main() {
    serve_plugin(&GStatPlugin, MsgPackSerializer {})
}
