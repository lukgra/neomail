//! HTML/plain-text -> styled ratatui lines, plus link extraction.

use html2text::render::RichAnnotation;
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

use crate::config::theme::{Theme, luminance};
use crate::mail::Mail;

pub struct Rendered {
    pub lines: Vec<Line<'static>>,
    pub links: Vec<String>,
}

pub fn render(mail: &Mail, width: usize, theme: &Theme) -> Rendered {
    let width = width.max(20);
    let mut links: Vec<String> = Vec::new();
    let mut lines: Vec<Line<'static>> = Vec::new();

    if let Some(html) = &mail.html {
        let tagged = html2text::from_read_rich(html.as_bytes(), width).unwrap_or_default();
        for tagged_line in tagged {
            let mut spans: Vec<Span<'static>> = Vec::new();
            let mut plain = String::new();
            for tagged_string in tagged_line.tagged_strings() {
                plain.push_str(&tagged_string.s);
                spans.push(Span::styled(
                    tagged_string.s.clone(),
                    style_for(&tagged_string.tag, theme),
                ));
                // Number each distinct link on first sight and mark it: "text[1]"
                for annotation in &tagged_string.tag {
                    if let RichAnnotation::Link(url) = annotation
                        && !links.contains(url)
                    {
                        links.push(url.clone());
                        let number = links.len();
                        spans.push(Span::styled(format!("[{number}]"), theme.dim()));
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
        for source_line in text.replace('\r', "").lines() {
            let style = if source_line.trim_start().starts_with('>') {
                theme.dim()
            } else {
                Style::default()
            };
            lines.push(Line::styled(source_line.to_owned(), style));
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
        for (index, url) in links.iter().enumerate() {
            lines.push(Line::styled(
                format!("[{}] {}", index + 1, url),
                theme.dim(),
            ));
        }
    }
    Rendered { lines, links }
}

fn readable(red: u8, green: u8, blue: u8, light_bg: bool) -> bool {
    let level = luminance(red, green, blue);
    if light_bg {
        level < 165.0
    } else {
        level > 90.0
    }
}

fn style_for(tags: &[RichAnnotation], theme: &Theme) -> Style {
    let mut style = Style::default();
    for annotation in tags {
        style = match annotation {
            RichAnnotation::Strong => style.add_modifier(Modifier::BOLD),
            RichAnnotation::Emphasis => style.add_modifier(Modifier::ITALIC),
            RichAnnotation::Strikeout => style.add_modifier(Modifier::CROSSED_OUT),
            RichAnnotation::Code | RichAnnotation::Preformat(_) => style.patch(theme.code()),
            RichAnnotation::Link(_) => style
                .patch(theme.accent())
                .add_modifier(Modifier::UNDERLINED),
            RichAnnotation::Image(_) => style.patch(theme.image()).add_modifier(Modifier::ITALIC),
            // Honour inline text colours, but not ones that vanish against the background.
            RichAnnotation::Colour(colour)
                if readable(colour.r, colour.g, colour.b, theme.is_light()) =>
            {
                style.fg(theme.adapt(Color::Rgb(colour.r, colour.g, colour.b)))
            }
            _ => style,
        };
    }
    style
}

#[cfg(test)]
mod tests {
    use crate::config::theme::Theme;
    use crate::mail::Mail;
    use crate::ui::widgets::body::render;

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
        let rendered = render(&mail, 60, &Theme::from_config(&Default::default()).unwrap());
        assert_eq!(rendered.links, vec!["https://example.com".to_string()]);
        let all: String = rendered
            .lines
            .iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(all.contains("a link[1]"));
        assert!(all.contains("bold"));
    }
}
