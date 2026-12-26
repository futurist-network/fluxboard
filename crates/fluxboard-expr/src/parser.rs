//! Разбор текста формулы рекурсивным спуском.

use std::fmt;

use crate::ast::{BinOp, Expr, Ref, is_bare_char};

/// Предел глубины: и вложенности скобок/минусов/вызовов, и высоты дерева.
///
/// Защищает от переполнения стека при разборе, вычислении, печати и удалении
/// дерева. Следствие: цепочка вида `1 + 1 + …` допускает не больше
/// `MAX_DEPTH - 1` операций подряд — для длинных сумм есть `sum(…)`.
pub const MAX_DEPTH: usize = 128;

/// Вид ошибки разбора.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ParseErrorKind {
    /// Формула пуста или состоит из пробелов.
    Empty,
    /// Формула оборвалась там, где ожидалось значение.
    UnexpectedEnd,
    /// Символ, которого в этом месте быть не может.
    UnexpectedChar,
    /// Запятая вне списка аргументов функции (часто — десятичная запятая).
    UnexpectedComma,
    /// После законченного выражения идёт что-то, кроме оператора.
    TrailingInput,
    /// Открывающая скобка без закрывающей; позиция — открывающая скобка.
    UnclosedParen,
    /// Закрывающая скобка без открывающей.
    UnmatchedParen,
    /// Некорректное число (одиночная точка или слишком большое).
    InvalidNumber,
    /// После `@` нет идентификатора узла либо `@{}` пуст.
    EmptyRef,
    /// `{` в ссылке без `}`; позиция — открывающая скобка.
    UnclosedBrace,
    /// После точки в ссылке нет имени порта.
    EmptyPort,
    /// Имя без `@` и без скобок вызова; позиция — начало имени.
    BareIdentifier,
    /// Превышен [`MAX_DEPTH`].
    TooDeep,
}

/// Ошибка разбора формулы.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// Вид ошибки.
    pub kind: ParseErrorKind,
    /// Позиция в исходной строке в байтах (всегда на границе символа).
    pub pos: usize,
    /// Пояснение для пользователя.
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "позиция {}: {}", self.pos, self.message)
    }
}

impl std::error::Error for ParseError {}

fn err<T>(kind: ParseErrorKind, pos: usize, message: impl Into<String>) -> Result<T, ParseError> {
    Err(ParseError {
        kind,
        pos,
        message: message.into(),
    })
}

/// Разбирает формулу в дерево. Не паникует ни на каком входе.
pub fn parse(src: &str) -> Result<Expr, ParseError> {
    let mut p = Parser {
        src,
        pos: 0,
        nesting: 0,
    };
    p.skip_ws();
    if p.peek().is_none() {
        return err(ParseErrorKind::Empty, p.pos, "пустая формула");
    }
    let (expr, _) = p.expr()?;
    p.skip_ws();
    match p.peek() {
        None => Ok(expr),
        Some(',') => p.unexpected_comma(),
        Some(')') => err(
            ParseErrorKind::UnmatchedParen,
            p.pos,
            "лишняя закрывающая скобка `)`",
        ),
        Some(c) => err(
            ParseErrorKind::TrailingInput,
            p.pos,
            format!("лишний текст после выражения: `{c}`; ожидается оператор `+ - * /`"),
        ),
    }
}

/// Результат разбора подвыражения: дерево и его высота.
type Parsed = Result<(Expr, usize), ParseError>;

struct Parser<'a> {
    src: &'a str,
    /// Текущая позиция в байтах; всегда на границе символа.
    pos: usize,
    /// Текущая вложенность скобок, унарных минусов и вызовов.
    nesting: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn bump(&mut self) {
        if let Some(c) = self.peek() {
            self.pos += c.len_utf8();
        }
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.bump();
        }
    }

    /// Съедает символы, пока выполняется условие; возвращает съеденный срез.
    fn take_while(&mut self, pred: impl Fn(char) -> bool) -> &str {
        let start = self.pos;
        while self.peek().is_some_and(&pred) {
            self.bump();
        }
        &self.src[start..self.pos]
    }

    fn too_deep<T>(pos: usize) -> Result<T, ParseError> {
        err(
            ParseErrorKind::TooDeep,
            pos,
            format!("слишком сложная формула: вложенность больше {MAX_DEPTH}"),
        )
    }

    /// Вход во вложенную конструкцию, начинающуюся в `pos`.
    fn enter(&mut self, pos: usize) -> Result<(), ParseError> {
        if self.nesting >= MAX_DEPTH {
            return Self::too_deep(pos);
        }
        self.nesting += 1;
        Ok(())
    }

    /// Высота узла над поддеревом высоты `height`; `pos` — место для ошибки.
    fn grow(height: usize, pos: usize) -> Result<usize, ParseError> {
        if height >= MAX_DEPTH {
            Self::too_deep(pos)
        } else {
            Ok(height + 1)
        }
    }

    fn unexpected_comma<T>(&self) -> Result<T, ParseError> {
        err(
            ParseErrorKind::UnexpectedComma,
            self.pos,
            "запятая допустима только между аргументами функции; дробная часть числа отделяется точкой",
        )
    }

    /// Общий разбор левоассоциативной цепочки бинарных операций.
    fn chain(
        &mut self,
        operand: fn(&mut Self) -> Parsed,
        op_of: fn(char) -> Option<BinOp>,
    ) -> Parsed {
        let (mut lhs, mut height) = operand(self)?;
        loop {
            self.skip_ws();
            let Some(op) = self.peek().and_then(op_of) else {
                return Ok((lhs, height));
            };
            let op_pos = self.pos;
            self.bump();
            let (rhs, rhs_height) = operand(self)?;
            height = Self::grow(height.max(rhs_height), op_pos)?;
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(rhs));
        }
    }

    fn expr(&mut self) -> Parsed {
        self.chain(Self::term, |c| match c {
            '+' => Some(BinOp::Add),
            '-' => Some(BinOp::Sub),
            _ => None,
        })
    }

    fn term(&mut self) -> Parsed {
        self.chain(Self::unary, |c| match c {
            '*' => Some(BinOp::Mul),
            '/' => Some(BinOp::Div),
            _ => None,
        })
    }

    fn unary(&mut self) -> Parsed {
        self.skip_ws();
        if self.peek() != Some('-') {
            return self.primary();
        }
        let minus_pos = self.pos;
        self.enter(minus_pos)?;
        self.bump();
        let (inner, height) = self.unary()?;
        self.nesting -= 1;
        Ok((Expr::Neg(Box::new(inner)), Self::grow(height, minus_pos)?))
    }

    fn primary(&mut self) -> Parsed {
        self.skip_ws();
        let start = self.pos;
        match self.peek() {
            None => err(
                ParseErrorKind::UnexpectedEnd,
                start,
                "формула оборвана: ожидается число, ссылка `@узел`, функция или `(`",
            ),
            Some(c) if c.is_ascii_digit() || c == '.' => self.number(),
            Some('@') => self.reference(),
            Some('(') => self.group(),
            Some(c) if c.is_alphabetic() || c == '_' => self.call_or_bare_name(),
            Some(',') => self.unexpected_comma(),
            Some(')') => err(
                ParseErrorKind::UnexpectedChar,
                start,
                "перед `)` пропущено значение",
            ),
            Some(c) => err(
                ParseErrorKind::UnexpectedChar,
                start,
                format!(
                    "неожиданный символ `{c}`: ожидается число, ссылка `@узел`, функция или `(`"
                ),
            ),
        }
    }

    fn number(&mut self) -> Parsed {
        let start = self.pos;
        self.take_while(|c| c.is_ascii_digit());
        if self.peek() == Some('.') {
            self.bump();
            self.take_while(|c| c.is_ascii_digit());
        }
        let text = &self.src[start..self.pos];
        match text.parse::<f64>() {
            Ok(n) if n.is_finite() => Ok((Expr::Num(n), 1)),
            Ok(_) => err(
                ParseErrorKind::InvalidNumber,
                start,
                "слишком большое число",
            ),
            Err(_) => err(
                ParseErrorKind::InvalidNumber,
                start,
                format!("некорректное число `{text}`"),
            ),
        }
    }

    /// Часть ссылки: короткая запись или `{…}`. `None` — части нет.
    fn ref_part(&mut self) -> Result<Option<String>, ParseError> {
        if self.peek() != Some('{') {
            let bare = self.take_while(is_bare_char);
            return Ok((!bare.is_empty()).then(|| bare.to_owned()));
        }
        let open = self.pos;
        self.bump();
        let inner = self.take_while(|c| c != '}').to_owned();
        if self.peek().is_none() {
            return err(
                ParseErrorKind::UnclosedBrace,
                open,
                "не закрыта фигурная скобка `{` в ссылке",
            );
        }
        self.bump();
        Ok((!inner.is_empty()).then_some(inner))
    }

    fn reference(&mut self) -> Parsed {
        let at = self.pos;
        self.bump();
        let Some(node) = self.ref_part()? else {
            return err(
                ParseErrorKind::EmptyRef,
                at,
                "после `@` ожидается идентификатор узла: `@узел` или `@{узел с-дефисом}`",
            );
        };
        let mut port = None;
        if self.peek() == Some('.') {
            let dot = self.pos;
            self.bump();
            port = self.ref_part()?;
            if port.is_none() {
                return err(
                    ParseErrorKind::EmptyPort,
                    dot,
                    "после точки в ссылке ожидается имя порта: `@узел.порт`",
                );
            }
        }
        Ok((Expr::Ref(Ref { node, port }), 1))
    }

    fn group(&mut self) -> Parsed {
        let open = self.pos;
        self.enter(open)?;
        self.bump();
        let parsed = self.expr()?;
        self.skip_ws();
        match self.peek() {
            Some(')') => {
                self.bump();
                self.nesting -= 1;
                Ok(parsed)
            }
            None => self.unclosed_paren(open),
            Some(',') => self.unexpected_comma(),
            Some(c) => err(
                ParseErrorKind::UnexpectedChar,
                self.pos,
                format!("неожиданный символ `{c}`: ожидается оператор или `)`"),
            ),
        }
    }

    fn unclosed_paren<T>(&self, open: usize) -> Result<T, ParseError> {
        err(ParseErrorKind::UnclosedParen, open, "не закрыта скобка `(`")
    }

    fn call_or_bare_name(&mut self) -> Parsed {
        let start = self.pos;
        let name = self.take_while(is_bare_char).to_owned();
        self.skip_ws();
        let is_function_name = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if self.peek() != Some('(') || !is_function_name {
            return err(
                ParseErrorKind::BareIdentifier,
                start,
                format!(
                    "непонятное имя `{name}`: ссылка на узел пишется как `@{name}` \
                     (с дефисом — `@{{…}}`), функция — со скобками"
                ),
            );
        }
        let open = self.pos;
        self.enter(open)?;
        self.bump();
        let mut args = Vec::new();
        let mut height = 0;
        self.skip_ws();
        if self.peek() == Some(')') {
            self.bump();
        } else {
            loop {
                let (arg, arg_height) = self.expr()?;
                args.push(arg);
                height = height.max(arg_height);
                self.skip_ws();
                match self.peek() {
                    Some(',') => self.bump(),
                    Some(')') => {
                        self.bump();
                        break;
                    }
                    None => return self.unclosed_paren(open),
                    Some(c) => {
                        return err(
                            ParseErrorKind::UnexpectedChar,
                            self.pos,
                            format!("неожиданный символ `{c}`: ожидается оператор, `,` или `)`"),
                        );
                    }
                }
            }
        }
        self.nesting -= 1;
        // Имена функций не зависят от регистра; в дереве — всегда нижний.
        Ok((
            Expr::Call(name.to_ascii_lowercase(), args),
            Self::grow(height, start)?,
        ))
    }
}
