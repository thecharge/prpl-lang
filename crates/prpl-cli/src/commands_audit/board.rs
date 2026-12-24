//! Report validated declarations independently from driver and hardware evidence.
use crate::commands_core::find_flag_value;
use prpl_config::board::BoardDefinition;
use prpl_diag::cli_message;
use serde_json::json;
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::Path;

pub(super) fn report(args: &[String]) -> u8 {
    let Some(file) = find_flag_value(args, "--board") else {
        eprintln!(cli_message!(option_value), "--board");
        return 3;
    };
    if args.iter().filter(|s| *s == "--board").count() != 1 {
        eprintln!(cli_message!(option_value), "--board");
        return 3;
    }
    let board = match BoardDefinition::from_file(Path::new(file)) {
        Ok(board) => board,
        Err(error) => {
            eprintln!(cli_message!(board_selection), error);
            return 3;
        }
    };
    let result = write_report(&board, args, io::stdout().lock());
    match result {
        Ok(()) => 0,
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => 0,
        Err(error) => {
            eprintln!(cli_message!(cannot_write), "stdout", error);
            3
        }
    }
}

fn write_report(board: &BoardDefinition, args: &[String], mut out: impl Write) -> io::Result<()> {
    if args
        .iter()
        .any(|arg| matches!(arg.as_str(), "--markdown" | "--md"))
    {
        markdown(board, out)
    } else {
        let routes: BTreeMap<_, _> = board
            .ports
            .iter()
            .map(|(name, port)| {
                let pins: BTreeMap<_, _> = board.port_signals(port).into_iter().collect();
                (name, json!({"kind": port.kind, "signals": pins, "driver_object": board.drivers.get(name)}))
            })
            .collect();
        let data = json!({
            "board": board.board,
            "silicon": board.controller_matrix(),
            "pins": board.pins,
            "ports": routes,
            "driver": "unverified",
            "compilation": "unverified",
            "physical": "unverified",
        });
        writeln!(out, "{data:#}")
    }
}

fn markdown(board: &BoardDefinition, mut out: impl Write) -> io::Result<()> {
    writeln!(out, "## Peripheral declarations for {}\n", board.board.mcu)?;
    writeln!(
        out,
        "| Controller | Silicon | Declared ports | Driver | Compilation | Physical |"
    )?;
    writeln!(out, "| --- | --- | --- | --- | --- | --- |")?;
    for (kind, support) in board.controller_matrix() {
        let silicon = match support {
            Some(true) => "Supported",
            Some(false) => "Unsupported",
            None => "Unknown",
        };
        let count = board.ports.values().filter(|p| p.kind == kind).count();
        writeln!(
            out,
            "| {kind} | {silicon} | {count} | Unverified | Unverified | Unverified |"
        )?;
    }
    Ok(())
}
