use clap::builder::styling::AnsiColor;
use std::fmt::Display;
use std::io::{self, IsTerminal, Write};
use unicode_width::UnicodeWidthStr;

pub fn print_success(msg: impl Display) -> io::Result<()> {
    if io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none() {
        let green = AnsiColor::Green.on_default();
        print_info(format_args!("{green}✓{green:#} {msg}"))
    } else {
        print_info(msg)
    }
}

pub fn print_info(msg: impl Display) -> io::Result<()> {
    writeln!(io::stdout().lock(), "{msg}")
}

pub fn print_table(headers: &[&str], rows: Vec<Vec<String>>) -> io::Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut widths: Vec<_> = headers.iter().map(|h| h.width()).collect();
    for row in &rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.width());
        }
    }

    let mut out = io::stdout().lock();
    write_row(&mut out, headers, &widths)?;
    for (i, width) in widths.iter().enumerate() {
        let edge = if i == 0 { "├" } else { "┼" };
        write!(out, "{edge}{}", "─".repeat(width + 2))?;
    }
    writeln!(out, "┤")?;
    for row in rows {
        write_row(&mut out, &row, &widths)?;
    }
    Ok(())
}

fn write_row(out: &mut impl Write, row: &[impl AsRef<str>], widths: &[usize]) -> io::Result<()> {
    for (cell, width) in row.iter().zip(widths) {
        let text = cell.as_ref();
        write!(
            out,
            "│ {text}{:padding$} ",
            "",
            padding = width - text.width()
        )?;
    }
    writeln!(out, "│")
}

/// One complete value per line, including for indefinite streams.
pub fn print_json(value: &impl serde::Serialize) -> anyhow::Result<()> {
    let mut out = io::stdout().lock();
    serde_json::to_writer(&mut out, value).map_err(io::Error::from)?;
    writeln!(out)?;
    Ok(())
}
