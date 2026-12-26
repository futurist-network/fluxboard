//! Дерево формулы, ссылки и каноническая печать.

use std::collections::HashSet;
use std::fmt;

/// Ссылка на значение другого узла: `@узел` или `@узел.порт`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ref {
    /// Идентификатор узла.
    pub node: String,
    /// Порт (ключ) узла; `None` — значение узла по умолчанию.
    pub port: Option<String>,
}

impl Ref {
    /// Ссылка на значение узла по умолчанию.
    pub fn node(node: impl Into<String>) -> Self {
        Self {
            node: node.into(),
            port: None,
        }
    }

    /// Ссылка на конкретный порт узла.
    pub fn port(node: impl Into<String>, port: impl Into<String>) -> Self {
        Self {
            node: node.into(),
            port: Some(port.into()),
        }
    }
}

/// Символ, допустимый в короткой (без фигурных скобок) записи идентификатора.
pub(crate) fn is_bare_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Печатает часть ссылки: коротко, если можно, иначе в фигурных скобках.
fn write_part(f: &mut fmt::Formatter<'_>, part: &str) -> fmt::Result {
    if !part.is_empty() && part.chars().all(is_bare_char) {
        f.write_str(part)
    } else {
        write!(f, "{{{part}}}")
    }
}

impl fmt::Display for Ref {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("@")?;
        write_part(f, &self.node)?;
        if let Some(port) = &self.port {
            f.write_str(".")?;
            write_part(f, port)?;
        }
        Ok(())
    }
}

/// Бинарная операция.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
}

impl BinOp {
    /// Знак операции.
    pub fn symbol(self) -> char {
        match self {
            BinOp::Add => '+',
            BinOp::Sub => '-',
            BinOp::Mul => '*',
            BinOp::Div => '/',
        }
    }

    fn precedence(self) -> u8 {
        match self {
            BinOp::Add | BinOp::Sub => 1,
            BinOp::Mul | BinOp::Div => 2,
        }
    }
}

/// Дерево формулы.
///
/// [`parse`](crate::parse) строит деревья не глубже [`MAX_DEPTH`](crate::MAX_DEPTH),
/// с неотрицательными конечными числами и именами функций в нижнем регистре.
/// Для таких деревьев печать через `Display` разбирается обратно в равное дерево.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// Числовой литерал.
    Num(f64),
    /// Ссылка на значение другого узла.
    Ref(Ref),
    /// Унарный минус.
    Neg(Box<Expr>),
    /// Бинарная операция: левый и правый операнды.
    Bin(BinOp, Box<Expr>, Box<Expr>),
    /// Вызов функции: имя и аргументы.
    Call(String, Vec<Expr>),
}

impl Expr {
    /// Различные ссылки формулы в порядке первого появления.
    pub fn refs(&self) -> Vec<Ref> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        self.for_each_ref(&mut |r| {
            if seen.insert(r) {
                out.push(r.clone());
            }
        });
        out
    }

    fn for_each_ref<'a>(&'a self, visit: &mut impl FnMut(&'a Ref)) {
        match self {
            Expr::Num(_) => {}
            Expr::Ref(r) => visit(r),
            Expr::Neg(inner) => inner.for_each_ref(visit),
            Expr::Bin(_, lhs, rhs) => {
                lhs.for_each_ref(visit);
                rhs.for_each_ref(visit);
            }
            Expr::Call(_, args) => {
                for arg in args {
                    arg.for_each_ref(visit);
                }
            }
        }
    }

    /// Сила связывания узла: чем больше, тем реже нужны скобки.
    fn precedence(&self) -> u8 {
        match self {
            Expr::Bin(op, _, _) => op.precedence(),
            Expr::Neg(_) => 3,
            Expr::Num(_) | Expr::Ref(_) | Expr::Call(_, _) => 4,
        }
    }

    fn fmt_child(&self, f: &mut fmt::Formatter<'_>, parens: bool) -> fmt::Result {
        if parens {
            write!(f, "({self})")
        } else {
            write!(f, "{self}")
        }
    }
}

/// Каноническая запись: минимум скобок, пробелы вокруг бинарных операций.
impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Expr::Num(n) => write!(f, "{n}"),
            Expr::Ref(r) => write!(f, "{r}"),
            Expr::Neg(inner) => {
                f.write_str("-")?;
                inner.fmt_child(f, inner.precedence() < 3)
            }
            Expr::Bin(op, lhs, rhs) => {
                let p = op.precedence();
                lhs.fmt_child(f, lhs.precedence() < p)?;
                write!(f, " {} ", op.symbol())?;
                // Операции левоассоциативны: справа скобки нужны и при равной силе.
                rhs.fmt_child(f, rhs.precedence() <= p)
            }
            Expr::Call(name, args) => {
                write!(f, "{name}(")?;
                for (i, arg) in args.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{arg}")?;
                }
                f.write_str(")")
            }
        }
    }
}
