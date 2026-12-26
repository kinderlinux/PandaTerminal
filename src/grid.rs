use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Color {
    #[default]
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub fg: Color,
    pub bg: Color,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub dim: bool,
    pub inverse: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub style: Style,
}

#[derive(Clone, Debug)]
pub struct Grid {
    pub cols: usize,
    pub rows: usize,
    pub lines: VecDeque<Vec<Cell>>,
    pub cursor_x: usize,
    pub cursor_y: usize,
    pub cursor_visible: bool,
    pub application_cursor: bool,
    pub bracketed_paste: bool,
    pub title: Option<String>,
    pub scroll_top: usize,
    pub scroll_bottom: usize,
    pub scroll_offset: usize,
    scrollback_limit: usize,
    pub style: Style,
    pub(crate) saved: (usize, usize, Style),
    pub(crate) wrap_pending: bool,
    alternate: Option<Box<Grid>>,
    alternate_active: bool,
}

impl Grid {
    pub fn new(cols: usize, rows: usize) -> Self {
        Self::with_scrollback(cols, rows, 3000)
    }

    pub fn with_scrollback(cols: usize, rows: usize, scrollback_limit: usize) -> Self {
        let cols = cols.max(1);
        let rows = rows.max(1);
        Self {
            cols,
            rows,
            lines: (0..rows).map(|_| vec![Cell::default(); cols]).collect(),
            cursor_x: 0,
            cursor_y: 0,
            cursor_visible: true,
            application_cursor: false,
            bracketed_paste: false,
            title: None,
            scroll_top: 0,
            scroll_bottom: rows - 1,
            scroll_offset: 0,
            scrollback_limit,
            style: Style::default(),
            saved: (0, 0, Style::default()),
            wrap_pending: false,
            alternate: None,
            alternate_active: false,
        }
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        let cols = cols.max(1);
        let rows = rows.max(1);
        for line in &mut self.lines {
            line.resize(cols, Cell::default());
        }
        while self.lines.len() < rows {
            self.lines.push_back(vec![Cell::default(); cols]);
        }
        self.cols = cols;
        self.rows = rows;
        self.cursor_x = self.cursor_x.min(cols - 1);
        self.cursor_y = self.cursor_y.min(rows - 1);
        self.scroll_top = 0;
        self.scroll_bottom = rows - 1;
    }

    pub fn visible_lines(&self) -> impl Iterator<Item = &Vec<Cell>> {
        let start = self
            .lines
            .len()
            .saturating_sub(self.rows + self.scroll_offset);
        let end = (start + self.rows).min(self.lines.len());
        self.lines.iter().skip(start).take(end - start)
    }

    pub fn put(&mut self, ch: char) {
        if self.wrap_pending {
            self.cursor_x = 0;
            self.line_feed();
            self.wrap_pending = false;
        }
        let y = self.lines.len().saturating_sub(self.rows) + self.cursor_y;
        if let Some(line) = self.lines.get_mut(y) {
            line[self.cursor_x] = Cell {
                ch,
                style: self.style,
            };
        }
        if self.cursor_x + 1 >= self.cols {
            self.wrap_pending = true;
        } else {
            self.cursor_x += 1;
        }
        self.scroll_offset = 0;
    }

    pub fn line_feed(&mut self) {
        if self.cursor_y == self.scroll_bottom {
            self.scroll_up(1);
        } else {
            self.cursor_y = (self.cursor_y + 1).min(self.rows - 1);
        }
    }

    pub fn scroll_up(&mut self, count: usize) {
        for _ in 0..count {
            if self.scroll_top == 0 && self.scroll_bottom + 1 == self.rows {
                if self.alternate_active {
                    self.lines.pop_front();
                }
                self.lines.push_back(vec![Cell::default(); self.cols]);
            } else {
                let y = self.lines.len().saturating_sub(self.rows) + self.scroll_top;
                if y < self.lines.len() {
                    self.lines.remove(y);
                    let insert_at = (self.lines.len().saturating_sub(self.rows)
                        + self.scroll_bottom)
                        .min(self.lines.len());
                    self.lines
                        .insert(insert_at, vec![Cell::default(); self.cols]);
                }
            }
        }
        while self.lines.len() > self.rows + self.scrollback_limit {
            self.lines.pop_front();
        }
    }

    pub fn set_scrollback_limit(&mut self, limit: usize) {
        self.scrollback_limit = limit;
        while self.lines.len() > self.rows + self.scrollback_limit {
            self.lines.pop_front();
        }
        self.scroll_offset = self
            .scroll_offset
            .min(self.lines.len().saturating_sub(self.rows));
    }

    pub fn erase_line(&mut self, mode: usize) {
        let y = self.lines.len().saturating_sub(self.rows) + self.cursor_y;
        let line = &mut self.lines[y];
        let (start, end) = match mode {
            1 => (0, self.cursor_x + 1),
            2 => (0, self.cols),
            _ => (self.cursor_x, self.cols),
        };
        for cell in &mut line[start..end] {
            *cell = Cell::default();
        }
    }

    pub fn erase_display(&mut self, mode: usize) {
        let base = self.lines.len().saturating_sub(self.rows);
        match mode {
            2 | 3 => {
                for line in self.lines.iter_mut().skip(base).take(self.rows) {
                    line.fill(Cell::default());
                }
                if mode == 3 && !self.alternate_active {
                    while self.lines.len() > self.rows {
                        self.lines.pop_front();
                    }
                }
            }
            1 => {
                for line in self.lines.iter_mut().skip(base).take(self.cursor_y) {
                    line.fill(Cell::default());
                }
                self.erase_line(1);
            }
            _ => {
                self.erase_line(0);
                for line in self.lines.iter_mut().skip(base + self.cursor_y + 1) {
                    line.fill(Cell::default());
                }
            }
        }
    }

    pub fn insert_lines(&mut self, count: usize) {
        let y = self.lines.len().saturating_sub(self.rows) + self.cursor_y;
        for _ in 0..count {
            self.lines.insert(y, vec![Cell::default(); self.cols]);
            let bottom = self.lines.len().saturating_sub(self.rows) + self.scroll_bottom + 1;
            if bottom < self.lines.len() {
                self.lines.remove(bottom);
            }
        }
    }

    pub fn delete_lines(&mut self, count: usize) {
        let y = self.lines.len().saturating_sub(self.rows) + self.cursor_y;
        for _ in 0..count {
            if y < self.lines.len() {
                self.lines.remove(y);
                self.lines.insert(
                    self.lines.len().saturating_sub(self.rows) + self.scroll_bottom,
                    vec![Cell::default(); self.cols],
                );
            }
        }
    }

    pub fn insert_chars(&mut self, count: usize) {
        let y = self.lines.len().saturating_sub(self.rows) + self.cursor_y;
        let line = &mut self.lines[y];
        for _ in 0..count.min(self.cols - self.cursor_x) {
            line.insert(self.cursor_x, Cell::default());
            line.pop();
        }
    }

    pub fn delete_chars(&mut self, count: usize) {
        let y = self.lines.len().saturating_sub(self.rows) + self.cursor_y;
        let line = &mut self.lines[y];
        for _ in 0..count.min(self.cols - self.cursor_x) {
            line.remove(self.cursor_x);
            line.push(Cell::default());
        }
    }

    pub fn set_alternate(&mut self, enabled: bool) {
        if enabled == self.alternate_active {
            return;
        }
        if enabled {
            let mut alternate = Grid::new(self.cols, self.rows);
            alternate.title = self.title.clone();
            self.alternate = Some(Box::new(std::mem::replace(self, alternate)));
            self.alternate_active = true;
        } else if let Some(mut primary) = self.alternate.take() {
            primary.title = self.title.clone();
            *self = *primary;
            self.alternate_active = false;
        }
    }
}
