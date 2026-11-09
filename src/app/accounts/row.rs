//! The rows of the account form.

pub(super) const NAME: usize = 0;
pub(super) const USERNAME: usize = 1;
pub(super) const PASSWORD: usize = 2;
pub(super) const HOST: usize = 3;
pub(super) const PORT: usize = 4;
pub(super) const DISPLAY_NAME: usize = 5;
pub(super) const EMAIL: usize = 6;
pub(super) const SMTP_HOST: usize = 7;
pub(super) const SMTP_PORT: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Preset,
    Name,
    Username,
    Password,
    Host,
    Port,
    Security,
    DisplayName,
    Email,
    SmtpHost,
    SmtpPort,
    SmtpSecurity,
    SaveToSent,
}

impl Row {
    pub(super) const ADD: [Row; 13] = [
        Row::Preset,
        Row::Name,
        Row::Username,
        Row::Password,
        Row::Host,
        Row::Port,
        Row::Security,
        Row::DisplayName,
        Row::Email,
        Row::SmtpHost,
        Row::SmtpPort,
        Row::SmtpSecurity,
        Row::SaveToSent,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Row::Preset => "Provider",
            Row::Name => "Account name",
            Row::Username => "Username / email",
            Row::Password => "Password",
            Row::Host => "IMAP host",
            Row::Port => "IMAP port",
            Row::Security => "IMAP security",
            Row::DisplayName => "Your name",
            Row::Email => "Email address",
            Row::SmtpHost => "SMTP host",
            Row::SmtpPort => "SMTP port",
            Row::SmtpSecurity => "SMTP security",
            Row::SaveToSent => "Copy to Sent",
        }
    }

    /// Index into `Wizard::text` for rows that take typed text.
    pub fn text_index(self) -> Option<usize> {
        Some(match self {
            Row::Name => 0,
            Row::Username => 1,
            Row::Password => 2,
            Row::Host => 3,
            Row::Port => 4,
            Row::DisplayName => 5,
            Row::Email => 6,
            Row::SmtpHost => 7,
            Row::SmtpPort => 8,
            _ => return None,
        })
    }

    pub(super) fn is_smtp(self) -> bool {
        matches!(
            self,
            Row::SmtpHost | Row::SmtpPort | Row::SmtpSecurity | Row::SaveToSent
        )
    }
}
