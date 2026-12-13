//! Turning parsed header fields into display strings.

use mail_parser::{Address, DateTime};

use crate::mail::model::Addr;

pub(super) fn fmt_date(date: Option<&DateTime>) -> String {
    date.map(|date| {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            date.year, date.month, date.day, date.hour, date.minute
        )
    })
    .unwrap_or_default()
}

/// "Name <addr>" for every address, joined by commas.
pub(super) fn fmt_addrs(address: Option<&Address>) -> String {
    let Some(address) = address else {
        return String::new();
    };
    address
        .iter()
        .map(|entry| match (entry.name(), entry.address()) {
            (Some(name), Some(address)) => format!("{name} <{address}>"),
            (None, Some(addr)) => addr.to_string(),
            (Some(name), None) => name.to_string(),
            _ => String::new(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn addr_list(address: Option<&Address>) -> Vec<Addr> {
    address
        .map(|address| {
            address
                .iter()
                .filter_map(|entry| {
                    Some(Addr {
                        name: entry
                            .name()
                            .map(str::to_owned)
                            .filter(|name| !name.is_empty()),
                        email: entry.address()?.to_owned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Display name (or bare address) of the first entry, for compact list rows.
pub(super) fn first_name(address: Option<&Address>) -> String {
    address
        .and_then(|address| address.first())
        .and_then(|first| first.name().or_else(|| first.address()))
        .unwrap_or_default()
        .to_owned()
}
