//! ordq - keeps a queue of customer orders and submits them to the order API.

mod client;
mod commands;
mod config;
mod errors;
mod model;
mod report;
mod sender;
mod sha256;
mod store;
mod util;

use std::env;
use std::process;
use std::time::Duration;

use client::Api;
use config::Config;
use errors::{usage_error, AppError};
use store::Store;

const KEY_VARIABLE: &str = "ORDQ_API_KEY";
const CHANGING: [&str; 6] = ["import", "send", "check", "cancel", "retry", "purge"];
const READING: [&str; 4] = ["list", "show", "report", "log"];
const NEEDS_KEY: [&str; 2] = ["send", "check"];
const ONE_ARGUMENT: [&str; 4] = ["import", "show", "cancel", "retry"];
const NO_ARGUMENTS: [&str; 4] = ["send", "check", "purge", "report"];

fn check_arguments(command: &str, rest: &[String]) -> Result<(), AppError> {
    if ONE_ARGUMENT.contains(&command) && rest.len() != 1 {
        return Err(usage_error(format!(
            "{} takes exactly one argument",
            command
        )));
    }
    if NO_ARGUMENTS.contains(&command) && !rest.is_empty() {
        return Err(usage_error(format!("{} takes no arguments", command)));
    }
    if command == "log" && rest.len() > 1 {
        return Err(usage_error("log takes at most one argument"));
    }
    if command == "list" && !rest.is_empty() && (rest.len() != 2 || rest[0] != "--state") {
        return Err(usage_error("usage: list [--state STATE]"));
    }
    Ok(())
}

fn run_changing(
    command: &str,
    rest: &[String],
    config: &Config,
    store: &Store,
    key: String,
) -> Result<i32, AppError> {
    let mut orders = store.load_orders(config)?;
    match command {
        "import" => return commands::import_orders(config, store, &rest[0]),
        "cancel" => return commands::cancel(store, &mut orders, &rest[0]),
        "retry" => return commands::retry(store, &mut orders, &rest[0]),
        "purge" => return commands::purge(store, &orders),
        _ => {}
    }
    let api = Api {
        base_url: config.api_url.clone(),
        key,
        timeout: Duration::from_millis(config.timeout_ms),
    };
    if command == "send" {
        sender::send(config, store, &mut orders, &api)
    } else {
        sender::check(config, store, &mut orders, &api)
    }
}

fn run_reading(
    command: &str,
    rest: &[String],
    config: &Config,
    store: &Store,
) -> Result<i32, AppError> {
    if command == "log" {
        return report::log(store, rest.get(0).map_or("", String::as_str));
    }
    let orders = store.load_orders(config)?;
    match command {
        "list" => report::list_orders(&orders, rest.get(1).map_or("", String::as_str)),
        "show" => report::show(&orders, &rest[0]),
        _ => report::report(config, &orders),
    }
}

fn run(mut arguments: &[String]) -> Result<i32, AppError> {
    let mut config_path = config::DEFAULT_PATH;
    if arguments.first().map_or(false, |first| first == "--config") {
        config_path = arguments
            .get(1)
            .ok_or_else(|| usage_error("--config needs a file name"))?;
        arguments = &arguments[2..];
    }
    let (command, rest) = arguments
        .split_first()
        .ok_or_else(|| usage_error("usage: ordq [--config FILE] COMMAND [ARGS]"))?;
    let command = command.as_str();
    if !CHANGING.contains(&command) && !READING.contains(&command) {
        return Err(usage_error(format!("unknown command {}", command)));
    }
    check_arguments(command, rest)?;
    let config = config::load(config_path)?;
    let mut key = String::new();
    if NEEDS_KEY.contains(&command) {
        key = env::var(KEY_VARIABLE).unwrap_or_default();
        if key.is_empty() {
            return Err(usage_error(format!("{} is not set", KEY_VARIABLE)));
        }
    }
    let store = Store::new(&config.state_dir);
    if READING.contains(&command) {
        return run_reading(command, rest, &config, &store);
    }
    store.prepare()?;
    let _lock = store.acquire_lock()?;
    run_changing(command, rest, &config, &store, key)
}

fn main() {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let code = run(&arguments).unwrap_or_else(|error| {
        eprintln!("ordq: {}", error.message);
        error.code
    });
    process::exit(code);
}
