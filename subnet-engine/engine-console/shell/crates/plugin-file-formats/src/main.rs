use console_plugin::{MsgPackSerializer, serve_plugin};
use plugin_file_formats::FormatCmdsPlugin;

fn main() {
    serve_plugin(&FormatCmdsPlugin, MsgPackSerializer {})
}
