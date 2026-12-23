use console_plugin::{JsonSerializer, serve_plugin};
use plugin_increment_version::IncPlugin;

fn main() {
    serve_plugin(&IncPlugin, JsonSerializer {})
}
