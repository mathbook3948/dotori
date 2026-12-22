//! Takes a POSIX shell command line apart into the simple commands it runs, with those nested in
//! substitutions and subshells. It runs nothing and expands nothing. What it does not fully
//! understand it marks, so nobody takes the parts for the whole.

const DEEPEST: u8 = 16;

/// How a command is joined to the one before it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Joint {
    #[default]
    Next,
    And,
    Or,
    Pipe,
}

/// One word of a command, without its quotes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Word {
    pub(super) text: String,
    /// Whether the shell passes these very letters on, apart from a glob or a leading `~`.
    pub(super) fixed: bool,
    pub(super) glob: bool,
    /// Whether it starts with a `~` the shell expands.
    pub(super) tilde: bool,
    quoted: bool,
}

impl Word {
    fn quote(&mut self) {
        self.quoted = true;
        if self.text == "~" {
            self.fixed = false;
        }
    }
}

/// One command, with the files its output goes to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Simple {
    pub(super) words: Vec<Word>,
    pub(super) writes: Vec<Word>,
    pub(super) joint: Joint,
}

/// The commands of a command line. `plain` says that they are all of it: it is made only of
/// words, quotes, joints and redirected output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Script {
    pub(super) commands: Vec<Simple>,
    pub(super) plain: bool,
}

impl Script {
    pub(super) fn parse(text: &str) -> Self {
        Self::within(text, 0)
    }

    fn within(text: &str, depth: u8) -> Self {
        let mut reader = Reader {
            chars: text.chars().collect(),
            at: 0,
            heredocs: Vec::new(),
            script: Self {
                commands: Vec::new(),
                plain: true,
            },
        };
        reader.read(None, depth);
        reader.script
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Arrow {
    Out,
    Copy,
    In,
    Here,
}

#[derive(Default)]
struct Building {
    simple: Simple,
    word: Option<Word>,
    arrow: Option<Arrow>,
}

impl Building {
    fn word(&mut self) -> &mut Word {
        self.word.get_or_insert_with(|| Word {
            fixed: true,
            ..Word::default()
        })
    }

    fn drop_descriptor(&mut self) -> bool {
        let descriptor = self.word.as_ref().is_some_and(|word| {
            word.fixed && !word.quoted && word.text.chars().all(|c| c.is_ascii_digit())
        });
        if descriptor {
            self.word = None;
        }
        descriptor
    }
}

struct Reader {
    chars: Vec<char>,
    at: usize,
    heredocs: Vec<String>,
    script: Script,
}

const RESERVED: [&str; 16] = [
    "!", "{", "}", "case", "do", "done", "elif", "else", "esac", "fi", "for", "function", "if",
    "then", "until", "while",
];

impl Reader {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn next(&mut self) -> Option<char> {
        let next = self.peek();
        self.at += usize::from(next.is_some());
        next
    }

    fn take(&mut self, wanted: char) -> bool {
        let there = self.peek() == Some(wanted);
        self.at += usize::from(there);
        there
    }

    fn unclear(&mut self) {
        self.script.plain = false;
    }

    fn read(&mut self, until: Option<char>, depth: u8) {
        if depth > DEEPEST {
            self.unclear();
            self.at = self.chars.len();
            return;
        }
        let mut now = Building::default();
        while let Some(c) = self.next() {
            match c {
                ' ' | '\t' => self.end_word(&mut now),
                '\n' => {
                    self.end_command(&mut now, Joint::Next);
                    self.skip_heredocs();
                }
                ';' => self.end_command(&mut now, Joint::Next),
                '&' if self.take('&') => self.end_command(&mut now, Joint::And),
                '&' => {
                    self.unclear();
                    self.end_command(&mut now, Joint::Next);
                }
                '|' if self.take('|') => self.end_command(&mut now, Joint::Or),
                '|' => {
                    if self.take('&') {
                        self.unclear();
                    }
                    self.end_command(&mut now, Joint::Pipe);
                }
                '>' => self.out(&mut now),
                '<' => self.input(&mut now),
                '(' => {
                    self.unclear();
                    self.end_command(&mut now, Joint::Next);
                    self.read(Some(')'), depth + 1);
                }
                ')' => {
                    self.end_command(&mut now, Joint::Next);
                    if until == Some(')') {
                        return;
                    }
                    self.unclear();
                }
                '#' if now.word.is_none() => {
                    while self.peek().is_some_and(|c| c != '\n') {
                        self.at += 1;
                    }
                }
                '\\' => match self.next() {
                    Some('\n') => {}
                    Some(c) => {
                        let word = now.word();
                        word.quote();
                        word.text.push(c);
                    }
                    None => self.unclear(),
                },
                '\'' => {
                    let word = now.word();
                    word.quote();
                    loop {
                        match self.next() {
                            Some('\'') => break,
                            Some(c) => word.text.push(c),
                            None => {
                                self.unclear();
                                break;
                            }
                        }
                    }
                }
                '"' => self.quoted(now.word(), depth),
                '$' => self.expansion(now.word(), depth, false),
                '`' => self.backquoted(now.word(), depth),
                '~' => {
                    let word = now.word();
                    if word.text.is_empty() && !word.quoted {
                        word.tilde = true;
                    }
                    word.text.push('~');
                }
                '*' | '?' | '[' => {
                    let word = now.word();
                    word.glob = true;
                    word.text.push(c);
                }
                '{' | '}' => {
                    let word = now.word();
                    word.fixed = false;
                    word.text.push(c);
                }
                c => {
                    if c.is_control() || c.is_whitespace() {
                        self.unclear();
                    }
                    now.word().text.push(c);
                }
            }
        }
        if until.is_some() {
            self.unclear();
        }
        self.end_command(&mut now, Joint::Next);
    }

    fn end_word(&mut self, now: &mut Building) {
        let Some(word) = now.word.take() else {
            return;
        };
        match now.arrow.take() {
            Some(Arrow::Out) => {
                if !(word.fixed && !word.glob && word.text == "/dev/null") {
                    now.simple.writes.push(word);
                }
            }
            Some(Arrow::Copy) => {
                if word.text != "-" && !word.text.chars().all(|c| c.is_ascii_digit()) {
                    now.simple.writes.push(word);
                }
            }
            Some(Arrow::In) => {}
            Some(Arrow::Here) => self.heredocs.push(word.text),
            None => {
                let reserved = now.simple.words.is_empty()
                    && !word.quoted
                    && RESERVED.contains(&word.text.as_str());
                if reserved {
                    self.unclear();
                } else {
                    now.simple.words.push(word);
                }
            }
        }
    }

    fn end_command(&mut self, now: &mut Building, next: Joint) {
        self.end_word(now);
        if now.arrow.take().is_some() {
            self.unclear();
        }
        let done = std::mem::take(&mut now.simple);
        if !done.words.is_empty() || !done.writes.is_empty() {
            self.script.commands.push(done);
        } else if done.joint != Joint::Next || next != Joint::Next {
            self.unclear();
        }
        now.simple.joint = next;
    }

    fn out(&mut self, now: &mut Building) {
        if !now.drop_descriptor() {
            self.end_word(now);
        }
        now.arrow = Some(if self.take('&') {
            Arrow::Copy
        } else {
            if !self.take('>') {
                self.take('|');
            }
            Arrow::Out
        });
    }

    fn input(&mut self, now: &mut Building) {
        self.unclear();
        if !now.drop_descriptor() {
            self.end_word(now);
        }
        let here = self.take('<') && !self.take('<');
        if here {
            self.take('-');
        } else {
            let _ = self.take('&') || self.take('>');
        }
        now.arrow = Some(if here { Arrow::Here } else { Arrow::In });
    }

    fn skip_heredocs(&mut self) {
        for end in std::mem::take(&mut self.heredocs) {
            while self.at < self.chars.len() {
                let mut line = String::new();
                while let Some(c) = self.next() {
                    if c == '\n' {
                        break;
                    }
                    line.push(c);
                }
                if line.trim_start_matches('\t') == end {
                    break;
                }
            }
        }
    }

    fn quoted(&mut self, word: &mut Word, depth: u8) {
        word.quote();
        loop {
            match self.next() {
                Some('"') => return,
                Some('\\') => match self.next() {
                    Some('\n') => {}
                    Some(c @ ('$' | '`' | '"' | '\\')) => word.text.push(c),
                    Some(c) => word.text.extend(['\\', c]),
                    None => return self.unclear(),
                },
                Some('$') => self.expansion(word, depth, true),
                Some('`') => self.backquoted(word, depth),
                Some(c) => word.text.push(c),
                None => return self.unclear(),
            }
        }
    }

    fn expansion(&mut self, word: &mut Word, depth: u8, quoted: bool) {
        match self.peek() {
            Some('(') => {
                self.at += 1;
                word.fixed = false;
                word.text.push_str("$()");
                self.read(Some(')'), depth + 1);
            }
            Some('{') => {
                word.fixed = false;
                word.text.push('$');
                while let Some(c) = self.next() {
                    word.text.push(c);
                    if c == '}' {
                        return;
                    }
                    if ['$', '`', '\'', '"', '\\'].contains(&c) {
                        self.unclear();
                    }
                }
                self.unclear();
            }
            Some(c) if c.is_ascii_alphanumeric() || "_@*#?-$!".contains(c) => {
                word.fixed = false;
                word.text.push('$');
                if !(c.is_ascii_alphabetic() || c == '_') {
                    self.at += 1;
                    word.text.push(c);
                    return;
                }
                while let Some(c) = self
                    .peek()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                {
                    self.at += 1;
                    word.text.push(c);
                }
            }
            Some('\'' | '"') if !quoted => {
                word.fixed = false;
                self.unclear();
            }
            _ => word.text.push('$'),
        }
    }

    fn backquoted(&mut self, word: &mut Word, depth: u8) {
        word.fixed = false;
        word.text.push_str("$()");
        let mut inside = String::new();
        loop {
            match self.next() {
                Some('`') => break,
                Some('\\') => match self.next() {
                    Some(c @ ('`' | '\\' | '$')) => inside.push(c),
                    Some(c) => inside.extend(['\\', c]),
                    None => return self.unclear(),
                },
                Some(c) => inside.push(c),
                None => return self.unclear(),
            }
        }
        if depth >= DEEPEST {
            return self.unclear();
        }
        let nested = Script::within(&inside, depth + 1);
        self.script.plain &= nested.plain;
        self.script.commands.extend(nested.commands);
    }
}

#[cfg(test)]
#[path = "shell.test.rs"]
mod tests;
