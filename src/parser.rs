use crate::grid::{Color, Grid, Style};
use vte::{Params, Perform};

pub struct TerminalParser {
    parser: vte::Parser,
}

impl Default for TerminalParser {
    fn default() -> Self {
        Self {
            parser: vte::Parser::new(),
        }
    }
}

impl TerminalParser {
    pub fn advance(&mut self, grid: &mut Grid, bytes: &[u8]) {
        self.parser.advance(grid, bytes);
    }
}

impl Perform for Grid {
    fn print(&mut self, c: char) {
        self.put(c);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            b'\r' => {
                self.cursor_x = 0;
                self.wrap_pending = false;
            }
            b'\n' | 0x0b | 0x0c => {
                self.line_feed();
                self.wrap_pending = false;
            }
            0x08 => {
                self.cursor_x = self.cursor_x.saturating_sub(1);
                self.wrap_pending = false;
            }
            b'\t' => {
                self.cursor_x = ((self.cursor_x / 8 + 1) * 8).min(self.cols - 1);
                self.wrap_pending = false;
            }
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], _ignore: bool, action: char) {
        let params: Vec<usize> = params
            .iter()
            .map(|p| p.first().copied().unwrap_or(0) as usize)
            .collect();
        let p = |index: usize, default: usize| {
            params
                .get(index)
                .copied()
                .filter(|n| *n != 0)
                .unwrap_or(default)
        };
        if intermediates == b"?" {
            match action {
                'h' | 'l' => {
                    for mode in params {
                        let enabled = action == 'h';
                        match mode {
                            25 => self.cursor_visible = enabled,
                            1 => self.application_cursor = enabled,
                            2004 => self.bracketed_paste = enabled,
                            47 | 1047 | 1049 => self.set_alternate(enabled),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
            return;
        }
        match action {
            'A' => self.cursor_y = self.cursor_y.saturating_sub(p(0, 1)),
            'B' | 'e' => self.cursor_y = (self.cursor_y + p(0, 1)).min(self.rows - 1),
            'C' | 'a' => self.cursor_x = (self.cursor_x + p(0, 1)).min(self.cols - 1),
            'D' => self.cursor_x = self.cursor_x.saturating_sub(p(0, 1)),
            'E' => {
                self.cursor_y = (self.cursor_y + p(0, 1)).min(self.rows - 1);
                self.cursor_x = 0;
            }
            'F' => {
                self.cursor_y = self.cursor_y.saturating_sub(p(0, 1));
                self.cursor_x = 0;
            }
            'G' | '`' => self.cursor_x = p(0, 1).saturating_sub(1).min(self.cols - 1),
            'd' => self.cursor_y = p(0, 1).saturating_sub(1).min(self.rows - 1),
            'H' | 'f' => {
                self.cursor_y = p(0, 1).saturating_sub(1).min(self.rows - 1);
                self.cursor_x = p(1, 1).saturating_sub(1).min(self.cols - 1);
            }
            'J' => self.erase_display(params.first().copied().unwrap_or(0)),
            'K' => self.erase_line(params.first().copied().unwrap_or(0)),
            'L' => self.insert_lines(p(0, 1)),
            'M' => self.delete_lines(p(0, 1)),
            'P' => self.delete_chars(p(0, 1)),
            '@' => self.insert_chars(p(0, 1)),
            'r' => {
                self.scroll_top = p(0, 1).saturating_sub(1).min(self.rows - 1);
                self.scroll_bottom = p(1, self.rows)
                    .saturating_sub(1)
                    .min(self.rows - 1)
                    .max(self.scroll_top);
                self.cursor_x = 0;
                self.cursor_y = 0;
            }
            'm' => apply_sgr(&mut self.style, &params),
            _ => {}
        }
        self.wrap_pending = false;
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], _ignore: bool, byte: u8) {
        if !intermediates.is_empty() {
            return;
        }
        match byte {
            b'7' => self.saved = (self.cursor_x, self.cursor_y, self.style),
            b'8' => {
                self.cursor_x = self.saved.0.min(self.cols - 1);
                self.cursor_y = self.saved.1.min(self.rows - 1);
                self.style = self.saved.2;
            }
            b'D' => self.line_feed(),
            b'E' => {
                self.cursor_x = 0;
                self.line_feed();
            }
            b'M' => self.cursor_y = self.cursor_y.saturating_sub(1),
            _ => {}
        }
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell_terminated: bool) {
        if let Some((command, title)) = params.split_first() {
            if *command == b"0" || *command == b"2" {
                let mut text = Vec::new();
                for (index, part) in title.iter().enumerate() {
                    if index > 0 {
                        text.push(b';');
                    }
                    text.extend_from_slice(part);
                }
                self.title = Some(String::from_utf8_lossy(&text).into_owned());
            }
        }
    }
}

fn apply_sgr(style: &mut Style, params: &[usize]) {
    let mut i = 0;
    let params = if params.is_empty() { &[0][..] } else { params };
    while i < params.len() {
        match params[i] {
            0 => *style = Style::default(),
            1 => style.bold = true,
            2 => style.dim = true,
            3 => style.italic = true,
            4 => style.underline = true,
            7 => style.inverse = true,
            22 => {
                style.bold = false;
                style.dim = false;
            }
            23 => style.italic = false,
            24 => style.underline = false,
            27 => style.inverse = false,
            30..=37 => style.fg = Color::Indexed((params[i] - 30) as u8),
            39 => style.fg = Color::Default,
            40..=47 => style.bg = Color::Indexed((params[i] - 40) as u8),
            49 => style.bg = Color::Default,
            90..=97 => style.fg = Color::Indexed((params[i] - 90 + 8) as u8),
            100..=107 => style.bg = Color::Indexed((params[i] - 100 + 8) as u8),
            38 | 48 if i + 2 < params.len() && params[i + 1] == 5 => {
                let color = Color::Indexed(params[i + 2].min(255) as u8);
                if params[i] == 38 {
                    style.fg = color;
                } else {
                    style.bg = color;
                }
                i += 2;
            }
            38 | 48 if i + 4 < params.len() && params[i + 1] == 2 => {
                let color = Color::Rgb(
                    params[i + 2].min(255) as u8,
                    params[i + 3].min(255) as u8,
                    params[i + 4].min(255) as u8,
                );
                if params[i] == 38 {
                    style.fg = color;
                } else {
                    style.bg = color;
                }
                i += 4;
            }
            _ => {}
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Color;

    fn feed(input: &[u8]) -> Grid {
        let mut grid = Grid::new(10, 3);
        TerminalParser::default().advance(&mut grid, input);
        grid
    }

    #[test]
    fn saves_and_restores_cursor() {
        let grid = feed(b"abc\x1b7\x1b[3;5H\x1b8Z");
        assert_eq!(grid.lines[0][3].ch, 'Z');
    }

    #[test]
    fn backspace_moves_cursor_left() {
        let grid = feed(b"ab\x08c");
        assert_eq!(grid.lines[0][1].ch, 'c');
    }

    #[test]
    fn parses_256_and_truecolor() {
        let grid = feed(b"\x1b[38;5;200mA\x1b[38;2;1;2;3mB");
        assert_eq!(grid.lines[0][0].style.fg, Color::Indexed(200));
        assert_eq!(grid.lines[0][1].style.fg, Color::Rgb(1, 2, 3));
    }

    #[test]
    fn saves_osc_title_and_erases_display_and_line() {
        let grid = feed(b"hello\x1b]2;Test title\x07\x1b[1;3H\x1b[K\x1b[2J");
        assert_eq!(grid.title.as_deref(), Some("Test title"));
        assert!(grid.lines[0].iter().all(|cell| cell.ch == '\0'));
    }
}
