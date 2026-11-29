//! `chat` 可执行文件入口。

use clap::Parser;

use chat_adapter_cli::cli::Cli;
use chat_adapter_cli::commands::run;
use chat_adapter_cli::output::emit;

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let as_json = cli.json;

    match run(cli).await {
        Ok(()) => {}
        Err((exit_code, payload)) => {
            // 错误也走同一套输出格式：--json 时是 {"ok": false, ...}，
            // 否则逐行 key: value。这样调用方只需要解析一种形状。
            emit(false, &payload, as_json);
            std::process::exit(exit_code);
        }
    }
}
