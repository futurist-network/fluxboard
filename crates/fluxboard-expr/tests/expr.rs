//! Тесты разбора, печати и вычисления формул.

use fluxboard_expr::{
    BinOp, EvalError, Expr, MAX_DEPTH, ParseErrorKind as K, Ref, function_names, parse,
};

/// Вычисляет формулу без ссылок.
fn calc(src: &str) -> f64 {
    parse(src)
        .unwrap_or_else(|e| panic!("`{src}` не разобралась: {e}"))
        .eval(|_| None)
        .unwrap_or_else(|e| panic!("`{src}` не вычислилась: {e}"))
}

fn eval_err(src: &str) -> EvalError {
    parse(src).unwrap().eval(|_| None).unwrap_err()
}

fn num(n: f64) -> Box<Expr> {
    Box::new(Expr::Num(n))
}

// ---------- разбор и приоритеты ----------

#[test]
fn precedence_and_associativity() {
    let table: &[(&str, f64)] = &[
        ("1", 1.0),
        ("1 + 2", 3.0),
        ("1 + 2 * 3", 7.0),
        ("2 * 3 + 1", 7.0),
        ("(1 + 2) * 3", 9.0),
        ("10 - 4 - 3", 3.0),
        ("10 - (4 - 3)", 9.0),
        ("100 / 10 / 5", 2.0),
        ("100 / (10 / 5)", 50.0),
        ("2 * 3 / 4", 1.5),
        ("2 / 4 * 3", 1.5),
        ("1 + 2 - 3 + 4", 4.0),
        ("8 - 2 * 3 + 10 / 5", 4.0),
        ("2 * (3 + 4) * 5", 70.0),
        ("((((7))))", 7.0),
        ("1 - 2 * 3 - 4", -9.0),
    ];
    for &(src, expected) in table {
        assert_eq!(calc(src), expected, "{src}");
    }
}

#[test]
fn ast_shape() {
    assert_eq!(
        parse("1 - 2 - 3").unwrap(),
        Expr::Bin(
            BinOp::Sub,
            Box::new(Expr::Bin(BinOp::Sub, num(1.0), num(2.0))),
            num(3.0)
        ),
    );
    assert_eq!(
        parse("1 + 2 * 3").unwrap(),
        Expr::Bin(
            BinOp::Add,
            num(1.0),
            Box::new(Expr::Bin(BinOp::Mul, num(2.0), num(3.0)))
        ),
    );
    // Скобки не оставляют следа в дереве.
    assert_eq!(parse("((1))").unwrap(), Expr::Num(1.0));
}

#[test]
fn unary_minus() {
    let table: &[(&str, f64)] = &[
        ("-2", -2.0),
        ("-2*-3", 6.0),
        ("--2", 2.0),
        ("2--2", 4.0),
        ("2 - -2", 4.0),
        ("2---2", 0.0),
        ("-(1 + 2)", -3.0),
        ("-2 * 3", -6.0),
        ("2 * -3", -6.0),
        ("-2 - 3", -5.0),
        ("6 / -3", -2.0),
        ("- - - 1", -1.0),
        ("-abs(-3)", -3.0),
    ];
    for &(src, expected) in table {
        assert_eq!(calc(src), expected, "{src}");
    }
    // Минус связывает сильнее умножения: (-2) * 3, а не -(2 * 3).
    assert_eq!(
        parse("-2 * 3").unwrap(),
        Expr::Bin(BinOp::Mul, Box::new(Expr::Neg(num(2.0))), num(3.0)),
    );
    assert_eq!(
        parse("2--2").unwrap(),
        Expr::Bin(BinOp::Sub, num(2.0), Box::new(Expr::Neg(num(2.0)))),
    );
}

#[test]
fn numbers() {
    assert_eq!(calc("42"), 42.0);
    assert_eq!(calc("3.25"), 3.25);
    assert_eq!(calc(".5"), 0.5);
    assert_eq!(calc("5."), 5.0);
    assert_eq!(calc("007"), 7.0);
    assert_eq!(calc("0.1 + 0.2"), 0.1 + 0.2);
    // Экспоненциальной записи нет.
    assert_eq!(parse("1e5").unwrap_err().kind, K::TrailingInput);
}

#[test]
fn whitespace() {
    assert_eq!(calc("  1+2  "), 3.0);
    assert_eq!(calc("\t1\n+\r\n2 "), 3.0);
    assert_eq!(calc("1\u{a0}+\u{2003}2"), 3.0); // неразрывный и широкий пробелы
    assert_eq!(calc("sum ( 1 , 2 )"), 3.0);
    assert_eq!(calc("( 1 )"), 1.0);
    assert_eq!(parse(" @a + @b . c").unwrap_err().kind, K::TrailingInput);
    // Внутри числа и ссылки пробелов нет.
    assert_eq!(parse("1 2").unwrap_err().kind, K::TrailingInput);
    assert_eq!(parse("@ a").unwrap_err().kind, K::EmptyRef);
}

// ---------- ссылки ----------

#[test]
fn reference_syntax() {
    let cases: &[(&str, Ref)] = &[
        ("@a", Ref::node("a")),
        ("@node_1", Ref::node("node_1")),
        ("@42", Ref::node("42")),
        ("@станции", Ref::node("станции")),
        ("@a.out", Ref::port("a", "out")),
        ("@a.5", Ref::port("a", "5")),
        ("@{a-b}", Ref::node("a-b")),
        ("@{a-b}.out", Ref::port("a-b", "out")),
        ("@{a-b}.{порт 1}", Ref::port("a-b", "порт 1")),
        ("@a.{x-y}", Ref::port("a", "x-y")),
        ("@{3f2c-11ee.v2 (копия)}", Ref::node("3f2c-11ee.v2 (копия)")),
        ("@{ a }", Ref::node(" a ")),
    ];
    for (src, expected) in cases {
        assert_eq!(parse(src).unwrap(), Expr::Ref(expected.clone()), "{src}");
        // Печать ссылки разбирается обратно в неё же.
        assert_eq!(
            parse(&expected.to_string()).unwrap(),
            Expr::Ref(expected.clone())
        );
    }
    assert_eq!(Ref::node("a_1").to_string(), "@a_1");
    assert_eq!(Ref::port("a-b", "out").to_string(), "@{a-b}.out");
    assert_eq!(Ref::port("a", "p q").to_string(), "@a.{p q}");
}

#[test]
fn hyphen_in_bare_reference_is_always_subtraction() {
    // `@a-@b` и `@a-1` — вычитание.
    let e = parse("@a-@b").unwrap();
    assert_eq!(e.refs(), vec![Ref::node("a"), Ref::node("b")]);
    assert_eq!(
        e.eval(|r| Some(if r.node == "a" { 5.0 } else { 3.0 })),
        Ok(2.0)
    );
    assert_eq!(parse("@a-1").unwrap().eval(|_| Some(5.0)), Ok(4.0));
    // `@a-b` молча не превращается ни в ссылку `a-b`, ни во что-то ещё: это ошибка с подсказкой.
    let e = parse("@a-b").unwrap_err();
    assert_eq!((e.kind, e.pos), (K::BareIdentifier, 3));
    assert!(e.message.contains("@{"), "{}", e.message);
}

#[test]
fn refs_are_distinct_and_in_order_of_first_appearance() {
    let e = parse("@b + @a.x * @b - sum(@c, @a, @a.x, -@{d-e}) / @b.y").unwrap();
    assert_eq!(
        e.refs(),
        vec![
            Ref::node("b"),
            Ref::port("a", "x"),
            Ref::node("c"),
            Ref::node("a"),
            Ref::node("d-e"),
            Ref::port("b", "y"),
        ],
    );
    assert_eq!(parse("1 + 2").unwrap().refs(), vec![]);
}

// ---------- ошибки разбора ----------

#[test]
fn parse_errors_with_positions() {
    let table: &[(&str, K, usize)] = &[
        ("", K::Empty, 0),
        ("   ", K::Empty, 3),
        ("1 +", K::UnexpectedEnd, 3),
        ("1 + ", K::UnexpectedEnd, 4),
        ("-", K::UnexpectedEnd, 1),
        ("(", K::UnexpectedEnd, 1),
        ("sum(1,", K::UnexpectedEnd, 6),
        ("1 + * 2", K::UnexpectedChar, 4),
        ("2 # 3", K::TrailingInput, 2),
        ("#", K::UnexpectedChar, 0),
        ("()", K::UnexpectedChar, 1),
        ("sum(1,)", K::UnexpectedChar, 6),
        ("(1 2)", K::UnexpectedChar, 3),
        ("sum(1 2)", K::UnexpectedChar, 6),
        ("+1", K::UnexpectedChar, 0),
        ("1,5", K::UnexpectedComma, 1),
        ("(1,5)", K::UnexpectedComma, 2),
        (",", K::UnexpectedComma, 0),
        ("1 2", K::TrailingInput, 2),
        ("1 @a", K::TrailingInput, 2),
        ("1.2.3", K::TrailingInput, 3),
        ("2x", K::TrailingInput, 1),
        ("(1 + 2", K::UnclosedParen, 0),
        ("1 + (2 * (3 + 4)", K::UnclosedParen, 4),
        ("sum(1, 2", K::UnclosedParen, 3),
        ("1)", K::UnmatchedParen, 1),
        ("(1))", K::UnmatchedParen, 3),
        (".", K::InvalidNumber, 0),
        ("1 + .", K::InvalidNumber, 4),
        ("@", K::EmptyRef, 0),
        ("1 + @", K::EmptyRef, 4),
        ("@{}", K::EmptyRef, 0),
        ("@-a", K::EmptyRef, 0),
        ("@.x", K::EmptyRef, 0),
        ("@{abc", K::UnclosedBrace, 1),
        ("@a.{b", K::UnclosedBrace, 3),
        ("@a.", K::EmptyPort, 2),
        ("@a. b", K::EmptyPort, 2),
        ("@a.{}", K::EmptyPort, 2),
        ("@{a-b}.+1", K::EmptyPort, 6),
        ("stations", K::BareIdentifier, 0),
        ("2 * x", K::BareIdentifier, 4),
        ("станции * 2", K::BareIdentifier, 0),
        ("сумма(1)", K::BareIdentifier, 0),
        ("_", K::BareIdentifier, 0),
    ];
    for &(src, kind, pos) in table {
        let e = parse(src).expect_err(src);
        assert_eq!((e.kind, e.pos), (kind, pos), "`{src}`: {e}");
        assert!(!e.message.is_empty());
        assert!(
            src.is_char_boundary(e.pos),
            "`{src}`: позиция не на границе символа"
        );
        assert_eq!(e.to_string(), format!("позиция {pos}: {}", e.message));
    }
}

#[test]
fn parse_error_positions_are_bytes() {
    // «я» занимает два байта: позиция считается в байтах.
    let e = parse("@я + #").unwrap_err();
    assert_eq!((e.kind, e.pos), (K::UnexpectedChar, 6));
    let e = parse("@{яя").unwrap_err();
    assert_eq!((e.kind, e.pos), (K::UnclosedBrace, 1));
}

#[test]
fn too_large_number_is_rejected() {
    let e = parse(&format!("1 + {}", "9".repeat(400))).unwrap_err();
    assert_eq!((e.kind, e.pos), (K::InvalidNumber, 4));
    // Очень длинное, но представимое число — нормально.
    assert_eq!(calc(&format!("0.{}1", "0".repeat(400))), 0.0);
}

#[test]
fn depth_limit() {
    let parens = |n: usize| format!("{}1{}", "(".repeat(n), ")".repeat(n));
    assert!(parse(&parens(MAX_DEPTH)).is_ok());
    let e = parse(&parens(MAX_DEPTH + 1)).unwrap_err();
    assert_eq!((e.kind, e.pos), (K::TooDeep, MAX_DEPTH));

    let minuses = |n: usize| format!("{}1", "-".repeat(n));
    assert!(parse(&minuses(MAX_DEPTH - 1)).is_ok());
    assert_eq!(parse(&minuses(MAX_DEPTH)).unwrap_err().kind, K::TooDeep);

    let chain = |n: usize| format!("1{}", "+1".repeat(n));
    assert_eq!(calc(&chain(MAX_DEPTH - 1)), MAX_DEPTH as f64);
    let e = parse(&chain(MAX_DEPTH)).unwrap_err();
    assert_eq!((e.kind, e.pos), (K::TooDeep, 2 * MAX_DEPTH - 1));

    let calls = |n: usize| format!("{}1{}", "abs(".repeat(n), ")".repeat(n));
    assert!(parse(&calls(MAX_DEPTH - 1)).is_ok());
    assert_eq!(parse(&calls(MAX_DEPTH)).unwrap_err().kind, K::TooDeep);

    // Длинные суммы пишутся через sum: ширина не ограничена.
    let wide = format!("sum({})", vec!["1"; 10_000].join(","));
    assert_eq!(calc(&wide), 10_000.0);
}

#[test]
fn huge_hostile_inputs_do_not_overflow_the_stack() {
    let n = 200_000;
    for src in [
        "(".repeat(n),
        "-".repeat(n),
        "abs(".repeat(n),
        format!("1{}", "+1".repeat(n)),
        format!("1{}", "*(1".repeat(n)),
        format!("{}1{}", "(".repeat(n), ")".repeat(n)),
        "sum(".repeat(n) + &")".repeat(n),
    ] {
        assert_eq!(parse(&src).unwrap_err().kind, K::TooDeep, "{}…", &src[..8]);
    }
    // Фигурные скобки не вкладываются, так что и глубины здесь нет.
    assert_eq!(parse(&"@{".repeat(n)).unwrap_err().kind, K::UnclosedBrace);
}

// ---------- вычисление ----------

#[test]
fn functions() {
    let table: &[(&str, f64)] = &[
        ("sum(1)", 1.0),
        ("sum(1, 2, 3.5)", 6.5),
        ("min(3, 1, 2)", 1.0),
        ("min(5)", 5.0),
        ("max(3, 1, 2)", 3.0),
        ("max(-3, -1)", -1.0),
        ("abs(-3.5)", 3.5),
        ("abs(3.5)", 3.5),
        ("round(2.5)", 3.0),
        ("round(-2.5)", -3.0),
        ("round(2.4)", 2.0),
        ("round(2.71828, 2)", 2.72),
        ("round(1234.5, -2)", 1200.0),
        ("round(1250, -2)", 1300.0),
        ("round(1.5, 0)", 2.0),
        ("round(1.23456, 2.9)", 1.23),
        ("round(1.5, 400)", 1.5),
        ("round(1.5, 999999999999)", 1.5),
        ("round(1.5, -400)", 0.0),
        ("round(1.5, -999999999999)", 0.0),
        ("SUM(1, 2) + Max(1, 2)", 5.0),
        ("sum(1, 2) * 2", 6.0),
        ("max(min(1, 2), abs(-5), sum(1, 1))", 5.0),
        ("round(10 / 3, 3)", 3.333),
    ];
    for &(src, expected) in table {
        assert_eq!(calc(src), expected, "{src}");
    }
    // Имя функции приводится к нижнему регистру уже при разборе.
    assert_eq!(
        parse("SUM(1)").unwrap(),
        Expr::Call("sum".into(), vec![Expr::Num(1.0)])
    );
    assert_eq!(
        function_names().collect::<Vec<_>>(),
        ["sum", "min", "max", "abs", "round"],
    );
}

#[test]
fn eval_errors() {
    assert_eq!(
        eval_err("@a.x + 1"),
        EvalError::UnknownRef(Ref::port("a", "x"))
    );
    assert_eq!(eval_err("1 / 0"), EvalError::DivisionByZero);
    assert_eq!(eval_err("1 / (2 - 2)"), EvalError::DivisionByZero);
    assert_eq!(eval_err("0 / 0"), EvalError::DivisionByZero);
    assert_eq!(eval_err("1 / -0"), EvalError::DivisionByZero);
    assert_eq!(eval_err("foo(1)"), EvalError::UnknownFunction("foo".into()));
    // Неизвестная функция важнее ошибок в её аргументах.
    assert_eq!(
        eval_err("foo(1 / 0, @x)"),
        EvalError::UnknownFunction("foo".into())
    );

    let wrong = |name: &str, min, max, got| EvalError::WrongArgCount {
        name: name.into(),
        min,
        max,
        got,
    };
    assert_eq!(eval_err("sum()"), wrong("sum", 1, None, 0));
    assert_eq!(eval_err("min()"), wrong("min", 1, None, 0));
    assert_eq!(eval_err("abs()"), wrong("abs", 1, Some(1), 0));
    assert_eq!(eval_err("abs(1, 2)"), wrong("abs", 1, Some(1), 2));
    assert_eq!(eval_err("round()"), wrong("round", 1, Some(2), 0));
    assert_eq!(eval_err("round(1, 2, 3)"), wrong("round", 1, Some(2), 3));

    let big = "9".repeat(300);
    assert_eq!(eval_err(&format!("{big} * {big}")), EvalError::NonFinite);
    assert_eq!(
        eval_err(&format!("sum({big}, {big}) * {big}")),
        EvalError::NonFinite
    );
    // Не-число от вызывающего тоже не просачивается дальше.
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            parse("@a").unwrap().eval(|_| Some(bad)),
            Err(EvalError::NonFinite)
        );
        assert_eq!(
            parse("@a * 0").unwrap().eval(|_| Some(bad)),
            Err(EvalError::NonFinite)
        );
    }
}

#[test]
fn eval_error_messages_are_russian_and_specific() {
    assert_eq!(
        eval_err("@{a-b}.x").to_string(),
        "нет значения для ссылки `@{a-b}.x`"
    );
    assert_eq!(eval_err("1/0").to_string(), "деление на ноль");
    assert_eq!(eval_err("foo()").to_string(), "неизвестная функция `foo`");
    assert_eq!(
        eval_err("abs()").to_string(),
        "функция `abs` принимает ровно 1 аргументов, передано 0",
    );
    assert_eq!(
        eval_err("round()").to_string(),
        "функция `round` принимает от 1 до 2 аргументов, передано 0",
    );
    assert_eq!(
        eval_err("sum()").to_string(),
        "функция `sum` принимает не меньше 1 аргументов, передано 0",
    );
}

#[test]
fn validate_checks_functions_without_values() {
    assert_eq!(parse("@a + sum(@b, 1) / 0").unwrap().validate(), Ok(()));
    assert_eq!(
        parse("1 + abs(foo(@a))").unwrap().validate(),
        Err(EvalError::UnknownFunction("foo".into())),
    );
    assert!(matches!(
        parse("-abs(1, 2)").unwrap().validate(),
        Err(EvalError::WrongArgCount { got: 2, .. }),
    ));
}

#[test]
fn hand_built_deep_tree_is_rejected_not_overflowed() {
    let mut e = Expr::Num(1.0);
    for _ in 0..MAX_DEPTH {
        e = Expr::Neg(Box::new(e));
    }
    assert_eq!(e.eval(|_| None), Err(EvalError::TooDeep));
    assert_eq!(e.validate(), Err(EvalError::TooDeep));
}

#[test]
fn plan_example_with_scenarios() {
    let formula = parse("@stations * @rentals * @price * @days").unwrap();
    assert_eq!(
        formula.refs(),
        ["stations", "rentals", "price", "days"].map(Ref::node),
    );
    let base = |r: &Ref| match (r.node.as_str(), &r.port) {
        ("stations", None) => Some(5.0),
        ("rentals", None) => Some(4.0),
        ("price", None) => Some(20.0),
        ("days", None) => Some(30.0),
        _ => None,
    };
    assert_eq!(formula.eval(base), Ok(12000.0));
    // Сценарий «10 станций»: та же формула, другой resolver.
    let ten_stations = |r: &Ref| {
        if r.node == "stations" {
            Some(10.0)
        } else {
            base(r)
        }
    };
    assert_eq!(formula.eval(ten_stations), Ok(24000.0));
    // Resolver — обычное замыкание: его можно использовать повторно.
    assert_eq!(formula.eval(ten_stations), Ok(24000.0));
    assert_eq!(formula.eval(base), Ok(12000.0));
}

// ---------- каноническая печать ----------

#[test]
fn display_is_canonical() {
    let table: &[(&str, &str)] = &[
        ("1+2*3", "1 + 2 * 3"),
        ("(1+2)*3", "(1 + 2) * 3"),
        ("((1))+(2*3)", "1 + 2 * 3"),
        ("1-(2-3)", "1 - (2 - 3)"),
        ("(1-2)-3", "1 - 2 - 3"),
        ("1+(2+3)", "1 + (2 + 3)"),
        ("1/(2*3)", "1 / (2 * 3)"),
        ("1/2*3", "1 / 2 * 3"),
        ("-(1+2)", "-(1 + 2)"),
        ("-(2*3)", "-(2 * 3)"),
        ("-2*3", "-2 * 3"),
        ("--2", "--2"),
        ("2--2", "2 - -2"),
        ("2*-(3)", "2 * -3"),
        ("SUM( 1,2 ,@a )", "sum(1, 2, @a)"),
        ("sum()", "sum()"),
        ("@{a}.{b}", "@a.b"),
        ("1.50", "1.5"),
        ("5.", "5"),
        (".5", "0.5"),
        ("@stations*@rentals", "@stations * @rentals"),
    ];
    for &(src, canonical) in table {
        let e = parse(src).unwrap();
        assert_eq!(e.to_string(), canonical, "{src}");
        assert_eq!(parse(canonical).unwrap(), e, "{src}");
        // Каноническая форма — неподвижная точка.
        assert_eq!(parse(canonical).unwrap().to_string(), canonical);
    }
}

// ---------- случайные входы ----------

/// xorshift64*: маленький детерминированный генератор, чтобы не тянуть зависимости.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

fn resolver(r: &Ref) -> Option<f64> {
    // Часть ссылок «не существует», остальные получают значение от длины имени.
    let n = r.node.len() + r.port.as_ref().map_or(0, |p| 3 * p.len());
    (!n.is_multiple_of(5)).then_some(n as f64 - 2.5)
}

/// Сравнение результатов с точностью до бита (чтобы NaN/−0 не спрятались).
fn same(a: &Result<f64, EvalError>, b: &Result<f64, EvalError>) -> bool {
    match (a, b) {
        (Ok(x), Ok(y)) => x.to_bits() == y.to_bits(),
        (Err(x), Err(y)) => x == y,
        _ => false,
    }
}

/// Общие проверки для любой строки: нет паник, ошибки осмысленны, печать устойчива.
fn check_source(src: &str) -> bool {
    match parse(src) {
        Err(e) => {
            assert!(e.pos <= src.len(), "{src:?}: позиция {} за концом", e.pos);
            assert!(
                src.is_char_boundary(e.pos),
                "{src:?}: позиция внутри символа"
            );
            assert!(!e.message.is_empty());
            let _ = e.to_string();
            false
        }
        Ok(expr) => {
            let printed = expr.to_string();
            let reparsed = parse(&printed)
                .unwrap_or_else(|e| panic!("{src:?} → {printed:?} не разобралась: {e}"));
            assert_eq!(reparsed, expr, "{src:?} → {printed:?}");
            assert_eq!(reparsed.to_string(), printed);
            let value = expr.eval(resolver);
            assert!(same(&value, &reparsed.eval(resolver)));
            if let Ok(v) = value {
                assert!(v.is_finite(), "{src:?} дала {v}");
            }
            if let Err(e) = &value {
                let _ = e.to_string();
            }
            let _ = expr.validate();
            // Все ссылки различны.
            let refs = expr.refs();
            for (i, r) in refs.iter().enumerate() {
                assert!(!refs[..i].contains(r));
            }
            true
        }
    }
}

#[test]
fn fuzz_random_bytes() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..20_000 {
        let len = rng.below(40);
        let bytes: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        check_source(&String::from_utf8_lossy(&bytes));
    }
}

#[test]
fn fuzz_random_token_soup() {
    // Осмысленные обрывки дают куда больше удачных разборов, чем случайные байты.
    const PIECES: &[&str] = &[
        "1",
        "2",
        "0",
        "3.5",
        ".5",
        "7.",
        "10",
        "+",
        "-",
        "*",
        "/",
        "(",
        ")",
        ",",
        " ",
        "@a",
        "@b.x",
        "@{c-d}",
        "@{e f}.{g-h}",
        "@",
        ".",
        "{",
        "}",
        "sum(",
        "min(",
        "max(",
        "abs(",
        "round(",
        "foo(",
        "x",
        "я",
        "@я",
        "\n",
        "é",
        "9999999999",
    ];
    let mut rng = Rng(0xDEAD_BEEF_CAFE_F00D);
    let mut parsed = 0;
    for _ in 0..40_000 {
        let n = 1 + rng.below(12);
        let src: String = (0..n).map(|_| *rng.pick(PIECES)).collect();
        parsed += usize::from(check_source(&src));
    }
    // Тест не должен выродиться в проверку одних ошибок.
    assert!(parsed > 1_000, "разобралось всего {parsed}");
}

/// Случайное дерево в том виде, в каком его строит `parse`.
fn random_expr(rng: &mut Rng, depth: usize) -> Expr {
    const NODES: &[&str] = &["a", "node_1", "a-b", "станции", "x y", "9", "A.b", "{", " "];
    const PORTS: &[&str] = &["out", "p-1", "5", "выход", "a b"];
    const NAMES: &[&str] = &["sum", "min", "max", "abs", "round", "foo", "_f1"];
    let kind = if depth == 0 {
        rng.below(2)
    } else {
        rng.below(8)
    };
    match kind {
        0 => Expr::Num(match rng.below(4) {
            0 => rng.below(100) as f64,
            1 => rng.below(10_000) as f64 / 8.0,
            2 => rng.below(1000) as f64 / 10.0,
            // Произвольное конечное неотрицательное число, включая денормализованные и огромные.
            _ => {
                let x = f64::from_bits(rng.next()).abs();
                if x.is_finite() { x } else { 1.0 }
            }
        }),
        1 => Expr::Ref(Ref {
            node: (*rng.pick(NODES)).to_owned(),
            port: (rng.below(3) == 0).then(|| (*rng.pick(PORTS)).to_owned()),
        }),
        2 => Expr::Neg(Box::new(random_expr(rng, depth - 1))),
        3 => {
            let argc = rng.below(4);
            let args = (0..argc).map(|_| random_expr(rng, depth - 1)).collect();
            Expr::Call((*rng.pick(NAMES)).to_owned(), args)
        }
        _ => {
            let op = *rng.pick(&[BinOp::Add, BinOp::Sub, BinOp::Mul, BinOp::Div]);
            Expr::Bin(
                op,
                Box::new(random_expr(rng, depth - 1)),
                Box::new(random_expr(rng, depth - 1)),
            )
        }
    }
}

#[test]
fn fuzz_generated_expressions_round_trip() {
    let mut rng = Rng(0x0123_4567_89AB_CDEF);
    for _ in 0..5_000 {
        let depth = rng.below(7);
        let expr = random_expr(&mut rng, depth);
        let printed = expr.to_string();
        let reparsed =
            parse(&printed).unwrap_or_else(|e| panic!("{printed:?} не разобралась: {e}"));
        assert_eq!(reparsed, expr, "{printed}");
        assert!(
            same(&expr.eval(resolver), &reparsed.eval(resolver)),
            "{printed}"
        );
        assert_eq!(expr.refs(), reparsed.refs());
        // Печать без пробелов и с лишними скобками — то же дерево.
        let spaceless: String = printed.chars().filter(|c| *c != ' ').collect();
        if !printed.contains('{') {
            assert_eq!(parse(&spaceless).unwrap(), expr, "{spaceless}");
        }
        assert_eq!(parse(&format!("(({printed}))")).unwrap(), expr);
    }
}

/// Независимая проверка вычислителя: значение дерева считается напрямую по его структуре.
#[test]
fn fuzz_arithmetic_matches_reference_model() {
    fn model(e: &Expr) -> Option<f64> {
        let v = match e {
            Expr::Num(n) => *n,
            Expr::Neg(x) => -model(x)?,
            Expr::Bin(op, l, r) => {
                let (l, r) = (model(l)?, model(r)?);
                match op {
                    BinOp::Add => l + r,
                    BinOp::Sub => l - r,
                    BinOp::Mul => l * r,
                    BinOp::Div if r == 0.0 => return None,
                    BinOp::Div => l / r,
                }
            }
            _ => unreachable!(),
        };
        v.is_finite().then_some(v)
    }
    fn arith(rng: &mut Rng, depth: usize) -> Expr {
        match if depth == 0 { 0 } else { rng.below(6) } {
            0 => Expr::Num(rng.below(20) as f64 / 2.0),
            1 => Expr::Neg(Box::new(arith(rng, depth - 1))),
            _ => Expr::Bin(
                *rng.pick(&[BinOp::Add, BinOp::Sub, BinOp::Mul, BinOp::Div]),
                Box::new(arith(rng, depth - 1)),
                Box::new(arith(rng, depth - 1)),
            ),
        }
    }
    let mut rng = Rng(0xFEED_FACE_0BAD_F00D);
    for _ in 0..5_000 {
        let expr = arith(&mut rng, 5);
        let got = parse(&expr.to_string()).unwrap().eval(|_| None).ok();
        assert_eq!(
            got.map(f64::to_bits),
            model(&expr).map(f64::to_bits),
            "{expr}"
        );
    }
}
