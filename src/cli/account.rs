//! `neomail account ...`: interactive account management.

use std::io::{self, Write};

use anyhow::{Context, Result};
use secrecy::SecretString;

use crate::account::auth;
use crate::account::store::{self, Accounts};
use crate::account::{Account, Preset, Security, Smtp};
use crate::cli::AccountCommand;
use crate::mail::client;
use crate::mail::smtp;
use crate::mail::tls;

pub async fn run(command: AccountCommand) -> Result<()> {
    match command {
        AccountCommand::Add { preset } => add(preset).await,
        AccountCommand::List => list(),
        AccountCommand::Remove { name } => remove(&name),
        AccountCommand::Default { name } => set_default(&name),
        AccountCommand::Smtp { name } => setup_smtp(&name).await,
    }
}

async fn add(preset: Option<Preset>) -> Result<()> {
    let mut config = Accounts::load()?;
    let preset = match preset {
        Some(p) => p,
        None => choose_preset()?,
    };

    let name = prompt("Account name", Some(preset.default_name()))?;
    anyhow::ensure!(!name.is_empty(), "account name cannot be empty");
    anyhow::ensure!(
        config.find(&name).is_none(),
        "an account named '{name}' already exists"
    );

    match preset {
        Preset::Gmail => println!(
            "\nGmail needs an app password (Google Account > Security > 2-Step Verification >\n\
             App passwords). Your normal Google password will not work."
        ),
        Preset::ProtonBridge => println!(
            "\nProton Mail Bridge must be running. Use the IMAP username and password shown in\n\
             the Bridge settings, not your Proton account password."
        ),
        Preset::Generic => {}
    }

    let user_label = match preset {
        Preset::ProtonBridge => "Bridge username",
        _ => "Username / email address",
    };
    let username = prompt(user_label, None)?;
    anyhow::ensure!(!username.is_empty(), "username cannot be empty");

    let (host, port, security) = match preset.server() {
        Some(server) => (server.0.to_owned(), server.1, server.2),
        None => ask_server()?,
    };

    let mut password = rpassword::prompt_password("Password (hidden): ")?;
    if preset == Preset::Gmail {
        // Google displays app passwords in groups separated by spaces.
        password.retain(|c| !c.is_whitespace());
    }
    anyhow::ensure!(!password.is_empty(), "password cannot be empty");
    let password = SecretString::from(password);

    let mut account = Account {
        name,
        host,
        port,
        security,
        username,
        pinned_cert_sha256: None,
        display_name: None,
        email: None,
        smtp: None,
    };

    if preset == Preset::ProtonBridge {
        account.pinned_cert_sha256 = Some(review_certificate(&account).await?);
    }

    print!("Testing login... ");
    io::stdout().flush()?;
    let mut session = client::connect(&account, &password)
        .await
        .context("login test failed; nothing was saved")?;
    let _ = session.logout().await;
    println!("ok");

    ask_identity(&mut account)?;
    account.smtp = Some(ask_smtp(&account, Some(preset))?);
    test_smtp(&account, &password).await?;

    auth::set_password(&account.name, &password)
        .context("could not store the password in the system keychain")?;
    let name = account.name.clone();
    config.add(account)?;
    config.save()?;
    println!("Saved account '{name}'. Run `neomail` to open it.");
    Ok(())
}

/// Shows the server's self-signed certificate fingerprint and asks the user to trust it.
async fn review_certificate(account: &Account) -> Result<String> {
    let fp = client::probe_fingerprint(&account.host, account.port, account.security).await?;
    let hex = tls::format_fingerprint(&fp);
    println!("\nThe Bridge uses a self-signed certificate. Its SHA-256 fingerprint is:\n  {hex}");
    println!("neomail will only connect to a server presenting exactly this certificate.");
    let answer = prompt("Trust this certificate? (y/N)", None)?;
    anyhow::ensure!(
        answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes"),
        "certificate not trusted; nothing was saved"
    );
    Ok(hex)
}

/// Asks for the name and address used in From, when they can't be derived.
fn ask_identity(account: &mut Account) -> Result<()> {
    let name = prompt(
        "Your name for outgoing mail (optional)",
        account.display_name.as_deref(),
    )?;
    account.display_name = (!name.is_empty()).then_some(name);
    if !account.username.contains('@') {
        let email = prompt("Your email address", account.email.as_deref())?;
        anyhow::ensure!(email.contains('@'), "that is not an email address");
        account.email = Some(email);
    }
    Ok(())
}

/// Chooses the outgoing server: fixed by the preset, otherwise asked with a guess as default.
fn ask_smtp(account: &Account, preset: Option<Preset>) -> Result<Smtp> {
    if let Some(fixed) = preset.and_then(Preset::smtp) {
        println!(
            "Outgoing server: {}:{} ({})",
            fixed.host,
            fixed.port,
            fixed.security.label()
        );
        return Ok(fixed);
    }
    let guess = account.smtp.clone().unwrap_or_else(|| Smtp::guess(account));
    let host = prompt("SMTP host", Some(&guess.host))?;
    anyhow::ensure!(!host.is_empty(), "host cannot be empty");
    let security = match prompt("Security (tls/starttls)", Some(guess.security.label()))?
        .to_lowercase()
        .as_str()
    {
        "tls" => Security::Tls,
        "starttls" => Security::Starttls,
        other => anyhow::bail!("unknown security '{other}'"),
    };
    let default_port = match (security == guess.security, security) {
        (true, _) => guess.port,
        (false, Security::Tls) => 465,
        (false, Security::Starttls) => 587,
    };
    let port = prompt("Port", Some(&default_port.to_string()))?
        .parse()
        .context("port must be a number")?;
    let save = prompt(
        "Save a copy of sent mail to the Sent folder? (Y/n)",
        Some("y"),
    )?;
    Ok(Smtp {
        host,
        port,
        security,
        username: guess.username,
        save_to_sent: !save.eq_ignore_ascii_case("n") && !save.eq_ignore_ascii_case("no"),
    })
}

async fn test_smtp(account: &Account, password: &SecretString) -> Result<()> {
    print!("Testing SMTP login... ");
    io::stdout().flush()?;
    smtp::check(account, password)
        .await
        .context("SMTP login test failed; nothing was saved")?;
    println!("ok");
    Ok(())
}

async fn setup_smtp(name: &str) -> Result<()> {
    let mut config = Accounts::load()?;
    let mut account = config
        .find(name)
        .cloned()
        .with_context(|| format!("no account named '{name}'"))?;
    let password = auth::get_password(&account.name)
        .context("could not read the password from the system keychain")?;
    ask_identity(&mut account)?;
    account.smtp = Some(ask_smtp(&account, None)?);
    test_smtp(&account, &password).await?;
    if let Some(slot) = config.accounts.iter_mut().find(|a| a.name == name) {
        *slot = account;
    }
    config.save()?;
    println!("Saved. Press space then c in neomail to write a message.");
    Ok(())
}

fn choose_preset() -> Result<Preset> {
    println!("Choose a provider:");
    for (i, p) in Preset::ALL.iter().enumerate() {
        println!("  {}) {}", i + 1, p.label());
    }
    let answer = prompt("Provider", Some("1"))?;
    let idx: usize = answer.parse().context("enter a number from the list")?;
    Preset::ALL
        .get(idx.wrapping_sub(1))
        .copied()
        .context("no such provider")
}

fn ask_server() -> Result<(String, u16, Security)> {
    let host = prompt("IMAP host", None)?;
    anyhow::ensure!(!host.is_empty(), "host cannot be empty");
    let security = match prompt("Security (tls/starttls)", Some("tls"))?
        .to_lowercase()
        .as_str()
    {
        "tls" => Security::Tls,
        "starttls" => Security::Starttls,
        other => anyhow::bail!("unknown security '{other}'"),
    };
    let default_port = if security == Security::Tls {
        "993"
    } else {
        "143"
    };
    let port = prompt("Port", Some(default_port))?
        .parse()
        .context("port must be a number")?;
    Ok((host, port, security))
}

fn list() -> Result<()> {
    let config = Accounts::load()?;
    println!("Config: {}", store::path()?.display());
    if config.accounts.is_empty() {
        println!("No accounts yet. Run `neomail account add`.");
        return Ok(());
    }
    let default = config
        .accounts
        .get(config.default_index())
        .map(|a| a.name.as_str());
    for a in &config.accounts {
        let marker = if Some(a.name.as_str()) == default {
            "*"
        } else {
            " "
        };
        println!(
            "{marker} {:<12} {}  ({}:{}, {}{})",
            a.name,
            a.username,
            a.host,
            a.port,
            a.security.label(),
            if a.pinned_cert_sha256.is_some() {
                ", pinned cert"
            } else {
                ""
            },
        );
    }
    Ok(())
}

fn remove(name: &str) -> Result<()> {
    let mut config = Accounts::load()?;
    let account = config.remove(name)?;
    config.save()?;
    auth::delete_password(&account.name)
        .context("account removed, but its keychain entry could not be deleted")?;
    println!("Removed '{name}'.");
    Ok(())
}

fn set_default(name: &str) -> Result<()> {
    let mut config = Accounts::load()?;
    anyhow::ensure!(config.find(name).is_some(), "no account named '{name}'");
    config.default = Some(name.to_owned());
    config.save()?;
    println!("'{name}' will open on start.");
    Ok(())
}

fn prompt(label: &str, default: Option<&str>) -> Result<String> {
    match default {
        Some(d) => print!("{label} [{d}]: "),
        None => print!("{label}: "),
    }
    io::stdout().flush()?;
    let mut line = String::new();
    anyhow::ensure!(io::stdin().read_line(&mut line)? > 0, "input closed");
    let line = line.trim();
    Ok(if line.is_empty() {
        default.unwrap_or_default().to_owned()
    } else {
        line.to_owned()
    })
}
