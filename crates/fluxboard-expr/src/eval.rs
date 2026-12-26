//! Вычисление формулы и таблица встроенных функций.

use std::fmt;

use crate::ast::{BinOp, Expr, Ref};
use crate::parser::MAX_DEPTH;

/// Ошибка вычисления формулы.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum EvalError {
    /// Вызывающий не дал значения для ссылки.
    UnknownRef(Ref),
    /// Деление на ноль.
    DivisionByZero,
    /// Функции с таким именем нет.
    UnknownFunction(String),
    /// Неверное число аргументов функции.
    WrongArgCount {
        /// Имя функции.
        name: String,
        /// Наименьшее допустимое число аргументов.
        min: usize,
        /// Наибольшее допустимое число аргументов; `None` — без ограничения.
        max: Option<usize>,
        /// Сколько аргументов передано.
        got: usize,
    },
    /// Результат (или промежуточное значение, или значение ссылки) — не конечное число.
    NonFinite,
    /// Дерево глубже [`MAX_DEPTH`]; возможно только для деревьев, собранных вручную.
    TooDeep,
}

impl fmt::Display for EvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EvalError::UnknownRef(r) => write!(f, "нет значения для ссылки `{r}`"),
            EvalError::DivisionByZero => f.write_str("деление на ноль"),
            EvalError::UnknownFunction(name) => write!(f, "неизвестная функция `{name}`"),
            EvalError::WrongArgCount {
                name,
                min,
                max,
                got,
            } => {
                write!(f, "функция `{name}` принимает ")?;
                match max {
                    Some(max) if max == min => write!(f, "ровно {min}")?,
                    Some(max) => write!(f, "от {min} до {max}")?,
                    None => write!(f, "не меньше {min}")?,
                }
                write!(f, " аргументов, передано {got}")
            }
            EvalError::NonFinite => f.write_str("результат не является конечным числом"),
            EvalError::TooDeep => {
                write!(f, "слишком сложная формула: вложенность больше {MAX_DEPTH}")
            }
        }
    }
}

impl std::error::Error for EvalError {}

/// Встроенная функция. Аргументы приходят уже вычисленными и конечными,
/// их число — в пределах `min_args..=max_args`.
struct Function {
    name: &'static str,
    min_args: usize,
    /// `None` — сколько угодно.
    max_args: Option<usize>,
    apply: fn(&[f64]) -> f64,
}

const fn function(
    name: &'static str,
    min_args: usize,
    max_args: Option<usize>,
    apply: fn(&[f64]) -> f64,
) -> Function {
    Function {
        name,
        min_args,
        max_args,
        apply,
    }
}

/// Таблица функций. Новая функция — одна строка здесь; имя — в нижнем регистре.
const FUNCTIONS: &[Function] = &[
    function("sum", 1, None, |a| a.iter().sum()),
    function("min", 1, None, |a| {
        a.iter().copied().fold(f64::INFINITY, f64::min)
    }),
    function("max", 1, None, |a| {
        a.iter().copied().fold(f64::NEG_INFINITY, f64::max)
    }),
    function("abs", 1, Some(1), |a| a[0].abs()),
    function("round", 1, Some(2), |a| {
        round_to(a[0], a.get(1).copied().unwrap_or(0.0))
    }),
];

/// Имена встроенных функций (для подсказок в интерфейсе и для ИИ).
pub fn function_names() -> impl Iterator<Item = &'static str> {
    FUNCTIONS.iter().map(|f| f.name)
}

/// Округление до `digits` знаков после запятой, половина — от нуля.
/// Отрицательное `digits` округляет до десятков, сотен и т. д.; дробное усекается.
fn round_to(x: f64, digits: f64) -> f64 {
    // За этими пределами 10^digits всё равно выходит из диапазона f64.
    let digits = digits.clamp(-400.0, 400.0) as i32;
    let scale = 10f64.powi(digits.abs());
    if digits >= 0 {
        let scaled = x * scale;
        // Знаков больше, чем хранит f64: число уже «округлено».
        if scaled.is_finite() {
            scaled.round() / scale
        } else {
            x
        }
    } else if scale.is_finite() {
        (x / scale).round() * scale
    } else {
        0.0
    }
}

fn lookup(name: &str, got: usize) -> Result<&'static Function, EvalError> {
    let function = FUNCTIONS
        .iter()
        .find(|f| f.name == name)
        .ok_or_else(|| EvalError::UnknownFunction(name.to_owned()))?;
    if got < function.min_args || function.max_args.is_some_and(|max| got > max) {
        return Err(EvalError::WrongArgCount {
            name: name.to_owned(),
            min: function.min_args,
            max: function.max_args,
            got,
        });
    }
    Ok(function)
}

fn finite(value: f64) -> Result<f64, EvalError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EvalError::NonFinite)
    }
}

impl Expr {
    /// Вычисляет формулу. Значения ссылок даёт `resolver`; `None` означает
    /// «значения нет» и превращается в [`EvalError::UnknownRef`].
    ///
    /// Сценарии — забота вызывающего: одна и та же формула с разными
    /// `resolver` даёт значения для разных сценариев.
    pub fn eval(&self, resolver: impl Fn(&Ref) -> Option<f64>) -> Result<f64, EvalError> {
        self.eval_at(&resolver, 1)
    }

    /// Проверяет имена функций и число их аргументов, не вычисляя формулу.
    pub fn validate(&self) -> Result<(), EvalError> {
        self.validate_at(1)
    }

    fn eval_at(
        &self,
        resolver: &impl Fn(&Ref) -> Option<f64>,
        depth: usize,
    ) -> Result<f64, EvalError> {
        if depth > MAX_DEPTH {
            return Err(EvalError::TooDeep);
        }
        let value = match self {
            Expr::Num(n) => *n,
            Expr::Ref(r) => resolver(r).ok_or_else(|| EvalError::UnknownRef(r.clone()))?,
            Expr::Neg(inner) => -inner.eval_at(resolver, depth + 1)?,
            Expr::Bin(op, lhs, rhs) => {
                let l = lhs.eval_at(resolver, depth + 1)?;
                let r = rhs.eval_at(resolver, depth + 1)?;
                match op {
                    BinOp::Add => l + r,
                    BinOp::Sub => l - r,
                    BinOp::Mul => l * r,
                    BinOp::Div if r == 0.0 => return Err(EvalError::DivisionByZero),
                    BinOp::Div => l / r,
                }
            }
            Expr::Call(name, args) => {
                // Сначала имя и число аргументов: эта ошибка важнее ошибок в аргументах.
                let function = lookup(name, args.len())?;
                let values = args
                    .iter()
                    .map(|arg| arg.eval_at(resolver, depth + 1))
                    .collect::<Result<Vec<_>, _>>()?;
                (function.apply)(&values)
            }
        };
        finite(value)
    }

    fn validate_at(&self, depth: usize) -> Result<(), EvalError> {
        if depth > MAX_DEPTH {
            return Err(EvalError::TooDeep);
        }
        match self {
            Expr::Num(_) | Expr::Ref(_) => Ok(()),
            Expr::Neg(inner) => inner.validate_at(depth + 1),
            Expr::Bin(_, lhs, rhs) => {
                lhs.validate_at(depth + 1)?;
                rhs.validate_at(depth + 1)
            }
            Expr::Call(name, args) => {
                lookup(name, args.len())?;
                args.iter().try_for_each(|arg| arg.validate_at(depth + 1))
            }
        }
    }
}
