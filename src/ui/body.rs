//! HTML/plain-text -> styled ratatui lines, plus link extraction.

use html2text::render::RichAnnotation;
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

use crate::config::theme::Theme;
use crate::mail::Mail;

pub struct Rendered {
    pub lines: Vec<Line<'static>>,
    pub links: Vec<String>,
}

pub fn luminance(r: u8, g: u8, b: u8) -> f32 {
    0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32
}

pub fn render(mail: &Mail, width: usize, theme: &Theme) -> Rendered {
    let width = width.max(20);
    let mut links: Vec<String> = Vec::new();
    let mut lines: Vec<Line<'static>> = Vec::new();

    if let Some(html) = &mail.html {
        let tagged = html2text::from_read_rich(html.as_bytes(), width).unwrap_or_default();
        for tl in tagged {
            let mut spans: Vec<Span<'static>> = Vec::new();
            let mut plain = String::new();
            for ts in tl.tagged_strings() {
                plain.push_str(&ts.s);
                spans.push(Span::styled(ts.s.clone(), style_for(&ts.tag, theme)));
                // Number each distinct link on first sight and mark it: "text[1]"
                for a in &ts.tag {
                    if let RichAnnotation::Link(url) = a
                        && !links.contains(url)
                    {
                        links.push(url.clone());
                        let n = links.len();
                        spans.push(Span::styled(format!("[{n}]"), theme.dim()));
                    }
                }
            }
            let mut line = Line::from(spans);
            if plain.trim_start().starts_with('>') {
                line = line.style(theme.dim());
            }
            lines.push(line);
        }
    } else if let Some(text) = &mail.text {
        for l in text.replace('\r', "").lines() {
            let style = if l.trim_start().starts_with('>') {
                theme.dim()
            } else {
                Style::default()
            };
            lines.push(Line::styled(l.to_owned(), style));
        }
    } else {
        lines.push(Line::from("(no readable body)"));
    }

    if !links.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::styled(
            "Links (press l to open)",
            Style::default().add_modifier(Modifier::BOLD),
        ));
        for (i, u) in links.iter().enumerate() {
            lines.push(Line::styled(format!("[{}] {}", i + 1, u), theme.dim()));
        }
    }
    Rendered { lines, links }
}

fn readable(r: u8, g: u8, b: u8, light_bg: bool) -> bool {
    let l = luminance(r, g, b);
    if light_bg { l < 165.0 } else { l > 90.0 }
}

fn style_for(tags: &[RichAnnotation], theme: &Theme) -> Style {
    let mut st = Style::default();
    for a in tags {
        st = match a {
            RichAnnotation::Strong => st.add_modifier(Modifier::BOLD),
            RichAnnotation::Emphasis => st.add_modifier(Modifier::ITALIC),
            RichAnnotation::Strikeout => st.add_modifier(Modifier::CROSSED_OUT),
            RichAnnotation::Code | RichAnnotation::Preformat(_) => st.patch(theme.code()),
            RichAnnotation::Link(_) => st.patch(theme.accent()).add_modifier(Modifier::UNDERLINED),
            RichAnnotation::Image(_) => st.patch(theme.image()).add_modifier(Modifier::ITALIC),
            // Honour inline text colours, but not ones that vanish against the background.
            RichAnnotation::Colour(c) if readable(c.r, c.g, c.b, theme.is_light()) => {
                st.fg(theme.adapt(Color::Rgb(c.r, c.g, c.b)))
            }
            _ => st,
        };
    }
    st
}

#[cfg(test)]
mod tests {
    use crate::config::theme::Theme;
    use crate::mail::Mail;
    use crate::ui::body::render;

    #[test]
    fn renders_html_with_links_and_styles() {
        let mail = Mail {
            folder: String::new(),
            uid: 1,
            from: String::new(),
            to: String::new(),
            subject: String::new(),
            date: String::new(),
            html: Some(
                "<h1>Hi</h1><p>Some <b>bold</b> and <a href=\"https://example.com\">a link</a>.</p>\
                 <table><tr><td>a</td><td>b</td></tr></table><blockquote>quoted</blockquote>"
                    .into(),
            ),
            text: None,
            attachments: vec![],
            reply: Default::default(),
        };
        let r = render(&mail, 60, &Theme::from_config(&Default::default()).unwrap());
        assert_eq!(r.links, vec!["https://example.com".to_string()]);
        let all: String = r
            .lines
            .iter()
            .map(|l| l.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(all.contains("a link[1]"));
        assert!(all.contains("bold"));
    }
}
