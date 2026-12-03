// Tanggung jawab: parse expression dengan presedence operator LRM.
use crate::pesan;
use sv_ast::expression::{BinaryOp, Expr, UnaryOp};
use sv_lexer::spanned::SpannedToken;
use sv_lexer::token::Token;

/// Parse ekspresi penuh; rantai kiri-assosiatif per level presedence.
pub fn parse_expression(tokens: &[SpannedToken]) -> Result<(Expr, usize), String> {
    if tokens.is_empty() {
        return Err(pesan::harap(tokens, 0, "empty expression"));
    }
    // BUG-30: bentuk prefix `++a` punya efek samping dan bisa dievaluasi
    // berulang pada proses combinational, jadi belum didukung. Hanya posisi
    // awal yang diperiksa, karena slice token menyisipkan sisa statement
    // (misal langkah `i++` pada header `for`).
    if matches!(tokens[0].token, Token::Incr | Token::Decr) {
        return Err(pesan::tandai(
            tokens,
            0,
            "increment/decrement prefix dalam ekspresi belum didukung; \
             pakai statement terpisah `a++;`"
                .to_string(),
        ));
    }
    let (mut expr, mut idx) = parse_level(tokens, 1)?;

    // Operator kondisional paling lemah: `c ? a : b` (LRM §11.4.11).
    if idx < tokens.len() && tokens[idx].token == Token::Question {
        let span = tokens[idx].span;
        let (when_true, consumed) = parse_expression(&tokens[idx + 1..])?;
        idx += 1 + consumed;
        if idx >= tokens.len() || tokens[idx].token != Token::Colon {
            return Err(crate::pesan::harap(tokens, idx, "expected ':' in ternary"));
        }
        idx += 1;
        let (when_false, consumed) = parse_expression(&tokens[idx..])?;
        idx += consumed;
        expr = Expr::Ternary {
            condition: Box::new(expr),
            when_true: Box::new(when_true),
            when_false: Box::new(when_false),
            span,
        };
    }
    Ok((expr, idx))
}

/// Level rendah = kalah kuat. 1: `||` ... 9: `+ -`.
fn parse_level(tokens: &[SpannedToken], level: u8) -> Result<(Expr, usize), String> {
    if level > 10 {
        return parse_unary(tokens);
    }
    let (mut lhs, mut idx) = parse_level(tokens, level + 1)?;
    loop {
        if idx >= tokens.len() {
            break;
        }
        let op = match op_pada_level(&tokens[idx].token, level) {
            Some(op) => op,
            None => break,
        };
        let span = tokens[idx].span;
        let (rhs, makan) = parse_level(&tokens[idx + 1..], level + 1)?;
        idx += 1 + makan;
        lhs = Expr::Binary {
            op,
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
            span,
        };
    }
    Ok((lhs, idx))
}

/// Petakan token ke operator bila cocok dengan level presedence.
fn op_pada_level(token: &Token, level: u8) -> Option<BinaryOp> {
    match (token, level) {
        (Token::OrOr, 1) => Some(BinaryOp::LogOr),
        (Token::AndAnd, 2) => Some(BinaryOp::LogAnd),
        (Token::EqEq, 3) => Some(BinaryOp::Eq),
        (Token::BangEq, 3) => Some(BinaryOp::NotEq),
        (Token::BangEqEq, 3) => Some(BinaryOp::NotEqEq),
        // LRM §11.4.3: `inside` sama level dengan equality operator.
        (Token::Inside, 3) => Some(BinaryOp::Inside),
        (Token::Lt, 4) => Some(BinaryOp::Lt),
        (Token::Gt, 4) => Some(BinaryOp::Gt),
        // `->` — implikasi dalam SVA (LRM §11.4.10).
        (Token::Implies, 3) => Some(BinaryOp::Implies),
        // `<=` di konteks ekspresi = less-equal (LRM §11.4).
        (Token::NonBlocking, 4) => Some(BinaryOp::Le),
        (Token::Ge, 4) => Some(BinaryOp::Ge),
        (Token::Or, 5) => Some(BinaryOp::Or),
        (Token::Xor, 6) => Some(BinaryOp::Xor),
        (Token::And, 7) => Some(BinaryOp::And),
        (Token::Shl, 8) => Some(BinaryOp::Shl),
        (Token::Shr, 8) => Some(BinaryOp::Shr),
        // LRM §11.4.10: `>>>` sama presedensinya dengan `>>`.
        (Token::Sar, 8) => Some(BinaryOp::Sar),
        (Token::Plus, 9) => Some(BinaryOp::Add),
        (Token::Minus, 9) => Some(BinaryOp::Sub),
        (Token::Star, 9) => Some(BinaryOp::Mul),
        // LRM §11.4: `*`, `/`, `%` punya presedence yang sama.
        (Token::Slash, 9) => Some(BinaryOp::Div),
        (Token::Percent, 9) => Some(BinaryOp::Mod),
        // LRM §11.4.7: `**` punya presedence lebih tinggi dari `*`.
        (Token::Pow, 10) => Some(BinaryOp::Pow),
        _ => None,
    }
}

/// Operator unary dan reduction, semuanya paling kuat (LRM §11.4).
fn parse_unary(tokens: &[SpannedToken]) -> Result<(Expr, usize), String> {
    if tokens.is_empty() {
        return Err(pesan::harap(tokens, 0, "expected unary expression"));
    }
    let span = tokens[0].span;

    // `~&`, `~|`, `~^` dua karakter harus dicek sebelum token tunggal.
    if let Some(op) = reduction_ganda(&tokens[0].token, tokens.get(1).map(|t| &t.token)) {
        // Kedua token operator sudah dibaca, jadi operand mulai di posisi 2.
        let (operand, consumed) = parse_unary(&tokens[2..])?;
        return Ok((
            Expr::Unary {
                op,
                operand: Box::new(operand),
                span,
            },
            2 + consumed,
        ));
    }

    let op = match &tokens[0].token {
        Token::Tilde => Some(UnaryOp::BitNot),
        Token::Bang => Some(UnaryOp::LogNot),
        Token::Minus => Some(UnaryOp::BitNeg),
        Token::Plus => None, // unary plus: identitas, cukup dilewati
        Token::And => Some(UnaryOp::RedAnd),
        Token::Or => Some(UnaryOp::RedOr),
        Token::Xor => Some(UnaryOp::RedXor),
        Token::Shl => None, // `<<` adalah operator geser kiri biner, bukan unary
        Token::Shr => None, // `>>` adalah operator geser kanan biner, bukan unary
        _ => None,
    };

    match op {
        Some(op) => {
            let (operand, consumed) = parse_unary(&tokens[1..])?;
            Ok((
                Expr::Unary {
                    op,
                    operand: Box::new(operand),
                    span,
                },
                1 + consumed,
            ))
        }
        None if tokens[0].token == Token::Plus => {
            let (operand, consumed) = parse_unary(&tokens[1..])?;
            Ok((operand, 1 + consumed))
        }
        None => parse_postfix(tokens),
    }
}

/// Reduksi dua karakter: `~&`, `~|`, `~^` (LRM §11.4.9).
fn reduction_ganda(first: &Token, next: Option<&Token>) -> Option<UnaryOp> {
    if first != &Token::Tilde {
        return None;
    }
    match next {
        Some(Token::And) => Some(UnaryOp::RedNand),
        Some(Token::Or) => Some(UnaryOp::RedNor),
        Some(Token::Xor) => Some(UnaryOp::RedXnor),
        _ => None,
    }
}

/// Primary ditambah suffix bit-select/part-select dan referensi hierarkis:
/// `a[3:0]`, `a[0]`, `inst.member`, `inst.member[0]`, `a.b.c[1]` (LRM §6.6, §7.8).
///
/// Suffix boleh bertumpuk dan saling berselang-seling: seleksi `[...]` boleh
/// muncul sesudah `.member` dan sebaliknya, misal `inst.member[0]` atau
/// `mem[3].field`. Keduanya diurai dalam satu loop agar urutan bebas.
fn parse_postfix(tokens: &[SpannedToken]) -> Result<(Expr, usize), String> {
    let (mut base, mut idx) = parse_primary(tokens)?;

    // LRM §6.14: `pkg::type'(expr)` atau `type'(expr)` — type cast dengan
    // nama tipe hierarkis. `parse_primary` sudah menangani `Ident` tunggal
    // diikuti `'`, tapi `pkg::Type` dikembalikan sebagai `Expr::Ident` tanpa
    // memeriksa `'` di belakangnya.
    // `(2*Width)'(expr)` — size cast dengan lebar ekspresi.
    if idx < tokens.len() && tokens[idx].token == Token::Cast {
        let span = tokens[idx].span;
        idx += 1; // lewati '\''
                  // `'{...}` — unsized concatenation cast (LRM §6.14/§11.8.1).
        if idx < tokens.len() && tokens[idx].token == Token::LBrace {
            let (expr, consumed) = super::expression::parse_brace(&tokens[idx..])?;
            idx += consumed;
            let cast = match base {
                Expr::Ident { name, .. } => Expr::Cast {
                    type_name: name,
                    operand: Box::new(expr),
                    span,
                },
                other => Expr::SizeCastExpr {
                    width_expr: Box::new(other),
                    operand: Box::new(expr),
                    span,
                },
            };
            base = cast;
        } else if idx >= tokens.len() || tokens[idx].token != Token::LParen {
            return Err(pesan::harap(tokens, idx, "expected '(' setelah tanda cast"));
        } else {
            idx += 1;
            let (operand, consumed) = parse_expression(&tokens[idx..])?;
            idx += consumed;
            if idx >= tokens.len() || tokens[idx].token != Token::RParen {
                return Err(pesan::harap(tokens, idx, "expected ')' menutup cast"));
            }
            idx += 1;
            let cast = match base {
                Expr::Ident { name, .. } => Expr::Cast {
                    type_name: name,
                    operand: Box::new(operand),
                    span,
                },
                // Size cast dengan lebar ekspresi, misal `(2*Width)'(x)`.
                other => Expr::SizeCastExpr {
                    width_expr: Box::new(other),
                    operand: Box::new(operand),
                    span,
                },
            };
            base = cast;
        }
    }

    // LRM §13.4: `nama(argumen, ...)` adalah pemanggilan function. Handle
    // keduanya: `f(a)` sederhana dan `pkg::f(a)` hierarkis.
    if idx < tokens.len() && tokens[idx].token == Token::LParen {
        let nama = match &base {
            Expr::Ident { name, .. } => name.clone(),
            Expr::HierarchicalRef { parts, .. } => parts.join("::"),
            _ => {
                return Err(format!(
                    "expected nama function sebelum '(', dapat {:?}",
                    base
                ))
            }
        };
        let span = tokens[idx].span;
        let (args, consumed) = parse_function_args(&tokens[idx..])?;
        idx += consumed;
        base = Expr::FunctionCall {
            name: nama,
            args,
            span,
        };
    } else if let (Token::Ident(_), Some(&Token::LParen)) =
        (&tokens[0].token, tokens.get(1).map(|t| &t.token))
    {
        // `f(a)` dengan nama tunggal: parse_function_call mulai dari tokens[0].
        let (call, consumed) = parse_function_call(tokens)?;
        base = call;
        idx = consumed;
    }

    // Loop tunggal menangani `.member` dan `[...]` secara bergantian.
    loop {
        if idx < tokens.len() && tokens[idx].token == Token::Dot {
            idx += 1; // skip '.'
            if idx >= tokens.len() {
                return Err(pesan::harap(
                    tokens,
                    idx,
                    "expected nama setelah '.' pada referensi hierarkis",
                ));
            }
            let part = match &tokens[idx].token {
                Token::Ident(n) => n.clone(),
                other => return Err(format!("expected nama setelah '.', dapat {other:?}")),
            };
            idx += 1;
            // Gandakan bagian ke jalur hierarkis yang sudah ada, atau buat
            // jalur baru dari identifier dasar. `Select`/`SelectDynamic`
            // (hasil `[i]` atau `[msb:lsb]`) juga boleh diikuti `.member`,
            // misal `targ_group[i].field`.
            base = match base {
                Expr::HierarchicalRef { mut parts, span } => {
                    parts.push(part);
                    Expr::HierarchicalRef { parts, span }
                }
                Expr::Ident { name, span } => Expr::HierarchicalRef {
                    parts: vec![name, part],
                    span,
                },
                Expr::Select { span, .. }
                | Expr::SelectDynamic { span, .. }
                | Expr::IndexDynamic { span, .. } => Expr::MemberAccess {
                    base: Box::new(base),
                    member: part,
                    span,
                },
                _ => break,
            };
            // Method call: `obj.method(args)` is equivalent to `method(obj, args)`.
            // Object becomes first argument.
            if idx < tokens.len() && tokens[idx].token == Token::LParen {
                idx += 1; // skip '('
                let mut args = Vec::new();
                while idx < tokens.len() && tokens[idx].token != Token::RParen {
                    let (arg, consumed) = super::expression::parse_expression(&tokens[idx..])?;
                    args.push(arg);
                    idx += consumed;
                    if tokens.get(idx).map(|t| &t.token) == Some(&Token::Comma) {
                        idx += 1;
                    }
                }
                if idx >= tokens.len() {
                    return Err(pesan::harap(
                        tokens,
                        idx,
                        "expected ')' menutup pemanggilan method",
                    ));
                }
                idx += 1; // skip ')'
                          // Convert obj.method(args) to method(obj, args)
                let (object, method) = match base {
                    Expr::HierarchicalRef { mut parts, span } => {
                        let method = parts.pop().unwrap();
                        (Expr::HierarchicalRef { parts, span }, method)
                    }
                    Expr::Ident { name, span } => {
                        // Can't have method on bare ident without dot
                        return Err(format!(
                            "expected '.' before method name, dapat {:?}",
                            Token::LParen
                        ));
                    }
                    other => {
                        return Err(format!(
                            "expected object before method call, dapat {:?}",
                            other
                        ));
                    }
                };
                let mut all_args = vec![object];
                all_args.extend(args);
                base = Expr::FunctionCall {
                    name: method,
                    args: all_args,
                    span: tokens[idx - 1].span,
                };
            }
        } else if idx + 1 < tokens.len() && tokens[idx].token == Token::ColonColon {
            // `::` — scope resolution untuk hierarki paket, misal `pkg::func`.
            idx += 1;
            if idx >= tokens.len() {
                return Err(pesan::harap(tokens, idx, "expected nama setelah '::'"));
            }
            let part = match &tokens[idx].token {
                Token::Ident(n) => n.clone(),
                other => return Err(format!("expected nama setelah '::', dapat {other:?}")),
            };
            idx += 1;
            base = match base {
                Expr::HierarchicalRef { mut parts, span } => {
                    parts.push(part);
                    Expr::HierarchicalRef { parts, span }
                }
                Expr::Ident { name, span } => Expr::HierarchicalRef {
                    parts: vec![name, part],
                    span,
                },
                _ => break,
            };
        } else if idx < tokens.len() && tokens[idx].token == Token::LBracket {
            let span = tokens[idx].span;
            let (indeks, consumed) = parse_select_index(&tokens[idx + 1..])?;
            idx += 1 + consumed;
            if idx >= tokens.len() || tokens[idx].token != Token::RBracket {
                return Err(pesan::harap(tokens, idx, "expected ']' closing select"));
            }
            idx += 1;
            base = match indeks {
                Indeks::Konstanta(msb, lsb) => Expr::Select {
                    base: Box::new(base),
                    msb,
                    lsb,
                    span,
                },
                Indeks::Dinamis(index) => Expr::IndexDynamic {
                    base: Box::new(base),
                    index: Box::new(index),
                    span,
                },
                Indeks::PartDinamis { msb, lsb } => Expr::SelectDynamic {
                    base: Box::new(base),
                    msb: Box::new(msb),
                    lsb: Box::new(lsb),
                    span,
                },
                // Indexed part-select `[base +: width]`: MSB = base+width-1, LSB = base.
                Indeks::PartDinamisPlus { base, width } => {
                    let msb = Expr::Binary {
                        op: BinaryOp::Add,
                        lhs: Box::new(base.clone()),
                        rhs: Box::new(Expr::Binary {
                            op: BinaryOp::Sub,
                            lhs: Box::new(width.clone()),
                            rhs: Box::new(Expr::Number(1)),
                            span,
                        }),
                        span,
                    };
                    Expr::SelectDynamic {
                        base: Box::new(base.clone()),
                        msb: Box::new(msb),
                        lsb: Box::new(base),
                        span,
                    }
                }
                // Indexed part-select `[base -: width]`: MSB = base, LSB = base-width+1.
                Indeks::PartDinamisMinus { base, width } => {
                    let lsb = Expr::Binary {
                        op: BinaryOp::Sub,
                        lhs: Box::new(base.clone()),
                        rhs: Box::new(Expr::Binary {
                            op: BinaryOp::Sub,
                            lhs: Box::new(width.clone()),
                            rhs: Box::new(Expr::Number(1)),
                            span,
                        }),
                        span,
                    };
                    Expr::SelectDynamic {
                        base: Box::new(base.clone()),
                        msb: Box::new(base),
                        lsb: Box::new(lsb),
                        span,
                    }
                }
            };
        } else {
            break;
        }
    }

    Ok((base, idx))
}

/// Parse type cast ke tipe bertipe `nama_tipe'(ekspresi)` (LRM §6.14).
///
/// Token pertama sudah dipastikan identifier dan token kedua `Token::Cast`.
pub(super) fn parse_cast(tokens: &[SpannedToken]) -> Result<(Expr, usize), String> {
    let span = tokens[0].span;
    let type_name = match &tokens[0].token {
        Token::Ident(n) => n.clone(),
        Token::Void => "void".to_string(),
        other => return Err(format!("expected nama tipe pada cast, ditemukan {other:?}")),
    };
    parse_cast_body(type_name, tokens, span)
}

/// Parse `nama_tipe'(ekspresi)` setelah nama tipenya sudah diketahui.
fn parse_cast_body(
    type_name: String,
    tokens: &[SpannedToken],
    span: sv_lexer::span::Span,
) -> Result<(Expr, usize), String> {
    let mut idx = 2; // lewati identifier dan tanda `'`
    if tokens.get(idx).map(|t| &t.token) != Some(&Token::LParen) {
        return Err(pesan::harap(tokens, idx, "expected '(' setelah tanda cast"));
    }
    idx += 1;
    let (operand, consumed) = parse_expression(&tokens[idx..])?;
    idx += consumed;
    if tokens.get(idx).map(|t| &t.token) != Some(&Token::RParen) {
        return Err(pesan::harap(tokens, idx, "expected ')' menutup cast"));
    }
    idx += 1;
    Ok((make_cast(type_name, Box::new(operand), span), idx))
}

/// Bangun node cast sesuai jenis tipenya.
///
/// Nama tipe bawaan menghasilkan `BuiltinCast` yang sudah tahu lebarnya, dan
/// `None` menghasilkan `SizeCast` yang hanya mengubah lebar. Keduanya dipisah
/// karena perlakuan signedness-nya berbeda: tipe bawaan punya signedness
/// sendiri, sedangkan size cast mengikuti operand (LRM §6.14).
fn make_cast(type_name: String, operand: Box<Expr>, span: sv_lexer::span::Span) -> Expr {
    match tipe_bawaan(&type_name) {
        Some((width, signed)) => Expr::BuiltinCast {
            type_name,
            width,
            signed,
            operand,
            span,
        },
        None => Expr::Cast {
            type_name,
            operand,
            span,
        },
    }
}

/// Lebar dan signedness tipe bawaan SystemVerilog (LRM §6.16, Tabel 6-22).
///
/// `logic` dan `bit` tanpa `[msb:lsb]` adalah vektor 1 bit. Tabel ini diverifikasi
/// terhadap iverilog 12.0: `byte'(8'hA5)` dicetak `%0d` sebagai `-91` (jadi
/// bertanda), sedangkan `time'(-1)` sebagai 18446744073709551615 (unsigned).
fn tipe_bawaan(nama: &str) -> Option<(u32, bool)> {
    Some(match nama {
        // Bertanda: `byte`, `shortint`, `int`, `longint`, `integer`.
        // Tanpa tanda: `bit`, `logic`, `time`.
        "bit" => (1, false),
        "logic" => (1, false),
        "byte" => (8, true),
        "shortint" => (16, true),
        "int" => (32, true),
        "longint" => (64, true),
        "integer" => (32, true),
        "time" => (64, false),
        _ => return None,
    })
}

/// Nama sumber dari token tipe bawaan, untuk pesan dan node AST.
fn nama_tipe_bawaan(token: &Token) -> &'static str {
    match token {
        Token::Bit => "bit",
        Token::Logic => "logic",
        Token::Byte => "byte",
        Token::ShortInt => "shortint",
        Token::Int => "int",
        Token::LongInt => "longint",
        Token::Integer => "integer",
        Token::Time => "time",
        Token::Void => "void",
        other => unreachable!("nama_tipe_bawaan dipanggil dengan {other:?}"),
    }
}

/// Parse pemanggilan function `nama(arg, ...)` (LRM §13.4).
fn parse_function_call(tokens: &[SpannedToken]) -> Result<(Expr, usize), String> {
    let span = tokens[0].span;
    let name = match &tokens[0].token {
        Token::Ident(n) => n.clone(),
        other => return Err(format!("expected nama function, ditemukan {other:?}")),
    };
    let mut idx = 1; // lewati identifier
    if tokens.get(idx).map(|t| &t.token) != Some(&Token::LParen) {
        return Err(pesan::harap(
            tokens,
            idx,
            "expected '(' setelah nama function",
        ));
    }
    idx += 1;

    let mut args = Vec::new();
    while idx < tokens.len() && tokens[idx].token != Token::RParen {
        let (arg, consumed) = parse_expression(&tokens[idx..])?;
        args.push(arg);
        idx += consumed;
        if tokens.get(idx).map(|t| &t.token) == Some(&Token::Comma) {
            idx += 1;
        }
    }
    if tokens.get(idx).map(|t| &t.token) != Some(&Token::RParen) {
        return Err(pesan::harap(
            tokens,
            idx,
            "expected ')' closing argumen function",
        ));
    }
    idx += 1;

    Ok((Expr::FunctionCall { name, args, span }, idx))
}

/// Parse argumen function `(a, b, ...)` dimulai dari token `(`.
/// Mengembalikan `(argumen, jumlah_token_dikonsumsi_termasuk_`)_`).
fn parse_function_args(tokens: &[SpannedToken]) -> Result<(Vec<Expr>, usize), String> {
    if tokens.is_empty() || tokens[0].token != Token::LParen {
        return Err("expected '(' untuk argumen function".to_string());
    }
    let mut idx = 1; // lewati '('
    let mut args = Vec::new();
    while idx < tokens.len() && tokens[idx].token != Token::RParen {
        let (arg, consumed) = parse_expression(&tokens[idx..])?;
        args.push(arg);
        idx += consumed;
        if tokens.get(idx).map(|t| &t.token) == Some(&Token::Comma) {
            idx += 1;
        }
    }
    if tokens.get(idx).map(|t| &t.token) != Some(&Token::RParen) {
        return Err(pesan::harap(
            tokens,
            idx,
            "expected ')' penutup argumen function",
        ));
    }
    idx += 1; // lewati ')'
    Ok((args, idx))
}

/// Bentuk hasil parsing `[ ... ]` (LRM §7.8).
enum Indeks {
    /// `[N]` atau `[MSB:LSB]` dengan kedua batas konstanta.
    Konstanta(u32, u32),
    /// `[expr]` dengan `expr` non-konstanta; hanya untuk baca bit tunggal.
    Dinamis(Expr),
    /// `[MSB:LSB]` dengan salah satu atau kedua batas non-konstanta;
    /// irisan dinamis yang perlu helper runtime.
    PartDinamis { msb: Expr, lsb: Expr },
    /// Indexed part-select `[base +: width]` (LRM §7.8):
    /// ambil `width` bit mulai dari `base`, MSB = base+width-1, LSB = base.
    PartDinamisPlus { base: Expr, width: Expr },
    /// Indexed part-select `[base -: width]` (LRM §7.8):
    /// ambil `width` bit ending at `base`, MSB = base, LSB = base-width+1.
    PartDinamisMinus { base: Expr, width: Expr },
}

/// Parse isi `[ ... ]` setelah kurung siku pertama sudah dimakan.
///
/// Nilai balik `consumed` menghitung token indeks saja, belum `]`. Isi dibaca
/// sebagai satu ekspresi dulu lalu bentuknya ditentukan dari token penutupnya,
/// sehingga batas part-select boleh ekspresi apa pun — bukan hanya literal di
/// posisi kedua. Kalau tidak begitu, `a[W-1:0]` (idiom RTL paling umum) salah
/// rute ke jalur indeks dinamis dan gagal dengan pesan "expected ']'".
fn parse_select_index(tokens: &[SpannedToken]) -> Result<(Indeks, usize), String> {
    let closing = let_span(tokens).ok_or_else(|| "expected ']' closing select".to_string())?;

    // Bentuk kosong dan batas kosong ditolak lebih dulu agar pesan errornya
    // menyebut fitur yang ditolak, bukan error internal dari `parse_expression`.
    if tokens[0].token == Token::RBracket {
        return Err(crate::pesan::harap(
            tokens,
            0,
            "kurung siku seleksi kosong `[]` belum didukung",
        ));
    }
    if tokens[0].token == Token::Colon {
        return Err(crate::pesan::harap(
            tokens,
            0,
            "part-select dengan batas bawah kosong `[:lsb]` belum didukung",
        ));
    }

    // Wildcard indeks `a[*]` hanya sah di `$sampled`/signature argument (LRM §20.11),
    // bukan di seleksi biasa.
    if tokens[0].token == Token::Star {
        return Err("wildcard indeks `a[*]` belum didukung di seleksi".to_string());
    }
    // Indexed part-select `[base +: width]` (LRM §7.8):
    // ambil `width` bit mulai dari `base`, MSB = base+width-1, LSB = base.
    // Indexed part-select `[base -: width]` (LRM §7.8):
    // ambil `width` bit ending at `base`, MSB = base, LSB = base-width+1.
    if let Some(pos) = (1..closing).find(|&i| tokens[i].token == Token::Colon) {
        let arah = match tokens[pos - 1].token {
            Token::Plus => Some("+"),
            Token::Minus => Some("-"),
            _ => None,
        };
        if let Some(arah) = arah {
            // Parse base expression (tokens before `+`/`-`)
            let (base_expr, base_consumed) = parse_expression(&tokens[..pos - 1])?;
            if base_consumed != pos - 1 {
                return Err(crate::pesan::tandai(
                    tokens,
                    pos - 1,
                    format!(
                        "sisa token tak dikenal pada base indexed part-select: {:?}",
                        tokens[base_consumed..pos - 1]
                            .iter()
                            .map(|t| format!("{:?}", t.token))
                            .collect::<Vec<_>>()
                            .join(" ")
                    ),
                ));
            }
            // Skip `+` or `-` and `:`
            let after_op = pos + 1;
            // Parse width expression
            let (width_expr, width_consumed) = parse_expression(&tokens[after_op..closing])?;
            if after_op + width_consumed != closing {
                return Err(crate::pesan::tandai(
                    tokens,
                    after_op + width_consumed,
                    format!(
                        "sisa token tak dikenal pada width indexed part-select: {:?}",
                        tokens[after_op + width_consumed..closing]
                            .iter()
                            .map(|t| format!("{:?}", t.token))
                            .collect::<Vec<_>>()
                            .join(" ")
                    ),
                ));
            }
            if arah == "+" {
                return Ok((
                    Indeks::PartDinamisPlus {
                        base: base_expr,
                        width: width_expr,
                    },
                    closing,
                ));
            } else {
                return Ok((
                    Indeks::PartDinamisMinus {
                        base: base_expr,
                        width: width_expr,
                    },
                    closing,
                ));
            }
        }
    }

    let (expr, consumed) = parse_expression(&tokens[..closing])?;
    let setelah = tokens.get(consumed).map(|t| &t.token);

    match setelah {
        None => Err("expected ']' closing select".to_string()),
        // Part-select `[msb:lsb]`: batas boleh konstan atau dinamis.
        Some(Token::Colon) => {
            if consumed + 1 >= closing {
                return Err(crate::pesan::tandai(
                    tokens,
                    consumed,
                    "part-select dengan batas atas kosong `[msb:]` belum didukung".to_string(),
                ));
            }
            // `expr` sudah berisi msb expression (dari parse_expression di atas).
            let (lsb_expr, lsb_consumed) = parse_expression(&tokens[consumed + 1..closing])?;
            if consumed + 1 + lsb_consumed != closing {
                return Err(crate::pesan::tandai(
                    tokens,
                    consumed + 1 + lsb_consumed,
                    format!(
                        "sisa token tak dikenal pada part-select: {:?}",
                        tokens[consumed + 1 + lsb_consumed..closing]
                            .iter()
                            .map(|t| format!("{:?}", t.token))
                            .collect::<Vec<_>>()
                            .join(" ")
                    ),
                ));
            }
            let lsb = lsb_expr;
            // Kalau kedua batas konstanta, jadi Select konstan; kalau tidak,
            // jadi SelectDynamic yang butuh helper runtime.
            match (indeks_konstan(&expr), indeks_konstan(&lsb)) {
                (Some(msb_val), Some(lsb_val)) => {
                    Ok((Indeks::Konstanta(msb_val, lsb_val), closing))
                }
                _ => Ok((Indeks::PartDinamis { msb: expr, lsb }, closing)),
            }
        }
        Some(Token::RBracket) => {
            // Bentuk tunggal: literal berarti select konstan, selain itu dinamis.
            match indeks_konstan(&expr) {
                Some(nilai) => Ok((Indeks::Konstanta(nilai, nilai), consumed)),
                None => Ok((Indeks::Dinamis(expr), consumed)),
            }
        }
        Some(other) => Err(crate::pesan::tandai(
            tokens,
            consumed,
            format!("expected ']' closing select, ditemukan {other:?}"),
        )),
    }
}

/// Nilai indeks harus literal non-negatif dan diketahui; indeks parametrik belum
/// didukung. Literal `x`/`z` (`1'bx`) dianggap tidak diketahui, bukan 0 —
/// kalau tidak, `a[1'bx]` diam-diam memilih bit 0.
fn indeks_konstan(expr: &Expr) -> Option<u32> {
    match expr {
        Expr::Number(n) => u32::try_from(*n).ok(),
        Expr::Sized {
            value,
            unknown_mask,
            zmask,
            ..
        } => {
            if *unknown_mask != 0 || *zmask != 0 {
                return None;
            }
            u32::try_from(*value).ok()
        }
        _ => None,
    }
}

/// Cari posisi `]` yang menutup `[` pembuka, memperhitungkan kurung siku
/// bersarang. Tanpa hitungan kedalaman, `a[b[0]]` terpotong di `]` milik `b[0]`
/// dan ekspresi indeksnya gagal dipecah.
///
/// Slice yang diberikan **sudah tanpa** `[` pembukanya (sudah dimakan pemanggil),
/// jadi kedalaman mulai dari 1.
fn let_span(tokens: &[SpannedToken]) -> Option<usize> {
    let mut depth = 1usize;
    for (i, t) in tokens.iter().enumerate() {
        match t.token {
            Token::LBracket => depth += 1,
            Token::RBracket => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_primary(tokens: &[SpannedToken]) -> Result<(Expr, usize), String> {
    if tokens.is_empty() {
        return Err("expected primary expression".to_string());
    }

    match &tokens[0].token {
        Token::Ident(n) => {
            // LRM §6.14: `nama_tipe'(ekspresi)` adalah type cast, bukan
            // pemanggilan function. Keduanya diawali identifier dan `(`,
            // jadi pembedanya adalah tanda `'` di antaranya.
            if matches!(tokens.get(1).map(|t| &t.token), Some(&Token::Cast)) {
                let (cast, consumed) = parse_cast(tokens)?;
                return Ok((cast, consumed));
            }
            // LRM §6.6: nama dengan scope paket, misal `pkg::nama`, ditulis
            // sebagai `Ident` `:` `:` `Ident`. Gabungkan semua menjadi satu
            // identifier dengan pemisah `::`.
            let mut full_name = n.clone();
            let mut consumed = 1;
            while consumed + 1 < tokens.len()
                && matches!(
                    tokens.get(consumed).map(|t| &t.token),
                    Some(&Token::ColonColon)
                )
                && matches!(
                    tokens.get(consumed + 1).map(|t| &t.token),
                    Some(&Token::Ident(_))
                )
            {
                consumed += 2; // lewati `::` dan nama bagian
                if let Token::Ident(part) = &tokens[consumed - 1].token {
                    full_name.push_str("::");
                    full_name.push_str(part);
                }
            }
            Ok((Expr::ident(full_name, tokens[0].span), consumed))
        }
        // LRM §6.14: nama tipe bawaan adalah keyword, jadi tidak pernah
        // sampai sebagai `Token::Ident`. Tanpa cabang ini `integer'(x)` —
        // bentuk yang paling sering dipakai setelah typedef — gagal di lexer
        // karena `'` dibaca sebagai awal based literal yang basis-nya `(`.
        Token::Logic
        | Token::Bit
        | Token::Integer
        | Token::Int
        | Token::Byte
        | Token::ShortInt
        | Token::LongInt
        | Token::Time
        | Token::Void
            if matches!(tokens.get(1).map(|t| &t.token), Some(&Token::Cast)) =>
        {
            let span = tokens[0].span;
            let nama = nama_tipe_bawaan(&tokens[0].token);
            parse_cast_body(nama.to_string(), tokens, span)
        }
        // LRM §6.14: `16'(x)` adalah size cast — lebar eksplisit tanpa nama.
        // Signedness-nya ikut operand, jadi baru bisa ditentukan saat lowering.
        Token::SizeCast(width) => {
            let span = tokens[0].span;
            if tokens.get(1).map(|t| &t.token) != Some(&Token::LParen) {
                return Err(format!(
                    "size cast {width}' butuh operand dalam kurung, contoh {width}'(x)"
                ));
            }
            let mut idx = 2;
            let (operand, consumed) = parse_expression(&tokens[idx..])?;
            idx += consumed;
            if tokens.get(idx).map(|t| &t.token) != Some(&Token::RParen) {
                return Err(crate::pesan::harap(
                    tokens,
                    idx,
                    "expected ')' menutup size cast",
                ));
            }
            idx += 1;
            Ok((
                Expr::SizeCast {
                    width: *width,
                    operand: Box::new(operand),
                    span,
                },
                idx,
            ))
        }
        // LRM §6.14: `signed'(x)` dan `unsigned'(x)` hanya mengubah tanda.
        Token::Signed | Token::Unsigned
            if matches!(tokens.get(1).map(|t| &t.token), Some(&Token::Cast)) =>
        {
            let signed = tokens[0].token == Token::Signed;
            let span = tokens[0].span;
            let mut idx = 2; // lewati keyword dan tanda `'`()
            if tokens.get(idx).map(|t| &t.token) != Some(&Token::LParen) {
                return Err(pesan::harap(tokens, idx, "expected '(' setelah signed'"));
            }
            idx += 1;
            let (operand, consumed) = parse_expression(&tokens[idx..])?;
            idx += consumed;
            if tokens.get(idx).map(|t| &t.token) != Some(&Token::RParen) {
                return Err(pesan::harap(tokens, idx, "expected ')' menutup sign cast"));
            }
            idx += 1;
            Ok((
                Expr::SignCast {
                    signed,
                    operand: Box::new(operand),
                    span,
                },
                idx,
            ))
        }
        // LRM §11.8.1: `{a, b, c}` adalah concatenation primary expression,
        // misal sebagai RHS operator `inside`: `a inside {b, c, d}`.
        Token::LBrace => {
            let (expr, consumed) = parse_brace(tokens)?;
            Ok((expr, consumed))
        }
        // LRM §6.14: `'{...}` adalah concatenation dengan lebar yang diturunkan
        // dari konteks (unsized concatenation). `'` diabaikan, hanya parse brace.
        Token::Cast if matches!(tokens.get(1).map(|t| &t.token), Some(&Token::LBrace)) => {
            let (expr, consumed) = parse_brace(&tokens[1..])?;
            Ok((expr, consumed + 1))
        }
        // LRM §6.14: `'` tanpa lebar eksplisit diikuti based literal atau
        // number, misal `'0` atau `'hFF`. Ini adalah unsized cast — width
        // diturunkan dari konteks. Kita treat sebagai `'{1'b0}` (concat satu item).
        Token::Cast
            if matches!(
                tokens.get(1).map(|t| &t.token),
                Some(Token::Number(_)) | Some(Token::BasedNumber { .. })
            ) =>
        {
            let (operand, consumed) = parse_expression(&tokens[1..])?;
            Ok((
                Expr::Concat {
                    items: vec![operand],
                    span: tokens[0].span,
                },
                consumed + 1,
            ))
        }
        // LRM §6.14: `'` tanpa lebar eksplisit bukan size cast yang sah, dan
        // tanpa `s`/`b`/`o`/`d`/`h` juga bukan literal. Pesannya menyebut
        // bentuk yang benar.
        Token::Cast => Err(crate::pesan::harap(
            tokens,
            0,
            "size cast butuh lebar eksplisit, contoh 16'(x), bukan '(x)",
        )),
        Token::Number(n) => Ok((Expr::Number(*n), 1)),
        Token::BasedNumber {
            value,
            width,
            signed,
            unknown_mask,
            zmask,
        } => Ok((
            Expr::Sized {
                value: *value,
                width: *width,
                signed: *signed,
                unknown_mask: *unknown_mask,
                zmask: *zmask,
            },
            1,
        )),
        Token::LParen => {
            let (inner, mut consumed) = parse_expression(&tokens[1..])?;
            consumed += 1;
            if consumed >= tokens.len() || tokens[consumed].token != Token::RParen {
                // Tandai posisi token yang seharusnya ')' agar diagnostic tidak
                // jatuh ke baris terakhir (endmodule) — lihat svrust::pipeline.
                let pos = if consumed < tokens.len() {
                    consumed
                } else {
                    tokens.len().saturating_sub(1)
                };
                return Err(crate::pesan::tandai(
                    tokens,
                    pos,
                    "expected ')'".to_string(),
                ));
            }
            Ok((inner, consumed + 1))
        }
        Token::LBrace => parse_brace(tokens),
        // LRM §20: system function `$time` bernilai waktu simulasi berjalan.
        // LRM §11.4.7 / §20: `$signed(x)` dan `$unsigned(x)` identik dengan
        // `signed'(x)` / `unsigned'(x)` pada LRM §6.14 — hanya mengubah
        // signedness, lebar tetap. Nama keduanya keyword, jadi muncul sebagai
        // `SystemTask` dan bukan `Ident`.
        Token::SystemTask(nama) if matches!(nama.as_str(), "signed" | "unsigned") => {
            let span = tokens[0].span;
            if tokens.get(1).map(|t| &t.token) != Some(&Token::LParen) {
                return Err(format!("${nama} harus diikuti ekspresi dalam kurung"));
            }
            let (operand, consumed) = parse_expression(&tokens[2..])?;
            let mut idx = 2 + consumed;
            if tokens.get(idx).map(|t| &t.token) != Some(&Token::RParen) {
                return Err(pesan::tandai(
                    tokens,
                    idx,
                    format!("expected ')' menutup ${nama}"),
                ));
            }
            idx += 1;
            Ok((
                Expr::SignCast {
                    signed: nama == "signed",
                    operand: Box::new(operand),
                    span,
                },
                idx,
            ))
        }
        Token::SystemTask(nama) if nama == "time" => Ok((
            Expr::SystemTime {
                // `timescale` modul belum diketahui saat parsing;
                // `sv_ast::delay_unit::terapkan_module` yang mengisinya.
                unit: sv_ast::time_unit::TimeUnit::default_unit(),
                span: tokens[0].span,
            },
            1,
        )),
        // `$realtime` — waktu simulasi sebagai real (LRM §20.4).
        Token::SystemTask(nama) if nama == "realtime" => Ok((
            Expr::SystemTime {
                unit: sv_ast::time_unit::TimeUnit::default_unit(),
                span: tokens[0].span,
            },
            1,
        )),
        // LRM §20: `$bits(x)` adalah system function yang mengembalikan
        // lebar bit operandnya sebagai konstanta.
        Token::SystemTask(nama) if nama == "bits" => {
            let span = tokens[0].span;
            let mut idx = 1;
            if tokens.get(idx).map(|t| &t.token) != Some(&Token::LParen) {
                return Err(pesan::harap(tokens, idx, "expected '(' setelah $bits"));
            }
            idx += 1;
            let (operand, consumed) = parse_expression(&tokens[idx..])?;
            idx += consumed;
            if tokens.get(idx).map(|t| &t.token) != Some(&Token::RParen) {
                return Err(pesan::harap(
                    tokens,
                    idx,
                    "expected ')' menutup argumen $bits",
                ));
            }
            idx += 1;
            Ok((
                Expr::Bits {
                    operand: Box::new(operand),
                    span,
                },
                idx,
            ))
        }
        // Literal string dipertahankan sebagai node AST agar lebarnya dihitung
        // saat lowering dan tidak hilang sebelum codegen.
        Token::StringLiteral(teks) => {
            let span = tokens[0].span;
            Ok((
                Expr::StringConst {
                    value: teks.clone(),
                    span,
                },
                1,
            ))
        }
        // System task pemanggilan umum sebagai ekspresi, misal
        // `$value$plusargs({...}, ...)` (LRM §20). `signed`/`unsigned`/`time`/
        // `$bits` sudah ditangani di cabang di atas.
        Token::SystemTask(nama) if tokens.get(1).map(|t| &t.token) == Some(&Token::LParen) => {
            let span = tokens[0].span;
            let mut idx = 2; // lewati `$nama` dan `(`
            let mut args = Vec::new();
            while idx < tokens.len() && tokens[idx].token != Token::RParen {
                let (arg, consumed) = parse_expression(&tokens[idx..])?;
                args.push(arg);
                idx += consumed;
                if tokens.get(idx).map(|t| &t.token) == Some(&Token::Comma) {
                    idx += 1;
                }
            }
            if tokens.get(idx).map(|t| &t.token) != Some(&Token::RParen) {
                return Err(pesan::tandai(
                    tokens,
                    idx,
                    format!("expected ')' menutup ${nama}"),
                ));
            }
            idx += 1;
            Ok((
                Expr::FunctionCall {
                    name: format!("${nama}"),
                    args,
                    span,
                },
                idx,
            ))
        }
        // Directive (makro backtick yang tidak diperluas preprocessor, mis.
        // `` `NUM_REQUESTS ``, `` `DATA_LENGTH ``). Tangani sebagai
        // placeholder identifier agar ekspresi yang menggunakannya tidak gagal
        // total saat parsing.
        Token::Directive(nama) => {
            let span = tokens[0].span;
            Ok((
                Expr::Ident {
                    name: nama.clone(),
                    span,
                },
                1,
            ))
        }
        _ => Err(crate::pesan::tandai(
            tokens,
            0,
            format!(
                "expected identifier or number, ditemukan {:?}",
                tokens[0].token
            ),
        )),
    }
}

/// Parse `{...}`: replikasi `{N{expr}}` atau concatenation `{a, b, ...}`.
fn parse_brace(tokens: &[SpannedToken]) -> Result<(Expr, usize), String> {
    let span = tokens[0].span;

    // LRM §11.8.1 vs §11.8.2: `{ a, b }` (concatenation) dan
    // `{ n { x } }` (replication) sama-sama diawali kurung kurawal, dan
    // keduanya bisa muncul di ekspresi yang sama — `{ {2{a}}, b }` adalah
    // concatenation dengan item pertamanya replication.
    //
    // Karena itu replication dicoba lebih dulu (count boleh ekspresi konstanta
    // seperti `{WIDTH{1'b1}}` dengan `WIDTH` parameter modul, idiom RTL paling
    // umum), lalu kalau gagal dikembalikan ke jalur concatenation.
    match try_parse_replication(tokens, span) {
        Ok(hasil) => Ok(hasil),
        Err(replication_error) => match try_parse_concatenation(tokens, span) {
            Ok(hasil) => Ok(hasil),
            // "Bukan replication" berarti parse count tidak menemukan `{`;
            // itu jalur spekulatif untuk membedakan concatenation. Jika
            // concatenation juga gagal, laporkan token yang benar-benar gagal.
            Err(concatenation_error) if replication_error.starts_with("bukan replication:") => {
                Err(concatenation_error)
            }
            // Kalau bentuknya sudah menyerupai replication, error replication
            // lebih menjelaskan kenapa bentuk tersebut tidak valid.
            Err(_) => Err(replication_error),
        },
    }
}

/// Coba parse `{ count { value } }` (LRM §11.8.2).
fn try_parse_replication(
    tokens: &[SpannedToken],
    span: sv_lexer::span::Span,
) -> Result<(Expr, usize), String> {
    // Cek shift replication operator: `{<< n { ... }}` atau `{>> n { ... }}`.
    // Jika setelah `<<`/`>>` langsung ada `{`, count dianggap 1 (default),
    // misal `{<<{deny_mask}}`.
    let mut repl_idx = 1; // skip '{'
    if repl_idx < tokens.len() && matches!(tokens[repl_idx].token, Token::Shl | Token::Shr) {
        repl_idx += 1;
        Some(())
    } else {
        None
    };
    // Count boleh ekspresi apa pun; setelahnya harus ada `{` yang menandai awal
    // operand. Ini yang membedakan `{n{x}}` dari `{a, b}`.
    let (nilai_mulai, panjang_count) =
        if repl_idx < tokens.len() && tokens[repl_idx].token == Token::LBrace {
            // `{<<{x}}` — count default 1, `{` segera mengikuti shift operator.
            (repl_idx, 0)
        } else {
            let (_, panjang_count) = parse_expression(&tokens[repl_idx..])?;
            (repl_idx + panjang_count, panjang_count)
        };
    if tokens.get(nilai_mulai).map(|t| &t.token) != Some(&Token::LBrace) {
        return Err("bukan replication: tidak ada '{' setelah count".to_string());
    }
    // Count diparse sebagai ekspresi penuh supaya identifier parameter diterima;
    // nilainya di-resolve elaborator lewat tabel parameter.
    let (count, _) = if panjang_count == 0 {
        (Expr::Number(1), 0)
    } else {
        parse_expression(&tokens[repl_idx..])?
    };
    let (value, mut consumed) = parse_expression(&tokens[nilai_mulai + 1..])?;
    // LRM §11.8.2: bentuknya `{ constant_expression { concatenation } }` —
    // isinya concatenation, bukan replication lagi. `{2{2{a}}}` karena itu
    // tidak sah; iverilog juga menolaknya dengan `syntax error`.
    if matches!(value, Expr::Replicate { .. }) {
        return Err("replication di dalam replication tidak diizinkan".to_string());
    }
    // '{', [shift_op], count, '{' lalu operand.
    consumed = nilai_mulai + 1 + consumed;
    if tokens.get(consumed).map(|t| &t.token) != Some(&Token::RBrace) {
        return Err("expected '}' closing replication".to_string());
    }
    consumed += 1;
    if tokens.get(consumed).map(|t| &t.token) != Some(&Token::RBrace) {
        return Err("expected '}' closing replication".to_string());
    }
    consumed += 1;
    Ok((
        Expr::Replicate {
            count: Box::new(count),
            value: Box::new(value),
            span,
        },
        consumed,
    ))
}

/// Coba parse `{ a, b, ... }` (LRM §11.8.1).
fn try_parse_concatenation(
    tokens: &[SpannedToken],
    span: sv_lexer::span::Span,
) -> Result<(Expr, usize), String> {
    // Concatenation: satu atau lebih item **dipisah koma** (LRM §11.8.1).
    let mut items = Vec::new();
    let mut idx = 1;
    loop {
        if idx >= tokens.len() {
            return Err(pesan::harap(
                tokens,
                idx,
                "expected '}' closing concatenation",
            ));
        }
        if tokens[idx].token == Token::RBrace {
            break;
        }
        // `default: expr` dalam concatenation/pattern assignment —
        // default menentukan nilai untuk bit yang tidak ditentukan.
        if tokens[idx].token == Token::Default {
            idx += 1; // lewati 'default'
            if idx >= tokens.len() || tokens[idx].token != Token::Colon {
                return Err(pesan::harap(
                    tokens,
                    idx,
                    "expected ':' setelah 'default' dalam concatenation",
                ));
            }
            idx += 1; // lewati ':'
            let (default_expr, default_consumed) = parse_expression(&tokens[idx..])?;
            items.push(default_expr);
            idx += default_consumed;
            if idx >= tokens.len() {
                return Err(pesan::harap(
                    tokens,
                    idx,
                    "expected '}' closing concatenation",
                ));
            }
            match &tokens[idx].token {
                Token::RBrace => break,
                Token::Comma => idx += 1,
                other => {
                    return Err(format!(
                        "expected koma atau penutup kurung kurawal pada concatenation, \
                         ditemukan {other:?} @ line {} col {}",
                        tokens[idx].span.line, tokens[idx].span.col
                    ))
                }
            }
            continue;
        }
        let (item, consumed) = parse_expression(&tokens[idx..])?;
        idx += consumed;
        if idx >= tokens.len() {
            return Err(pesan::harap(
                tokens,
                idx,
                "expected '}' closing concatenation",
            ));
        }
        match &tokens[idx].token {
            Token::RBrace => {
                items.push(item);
                break;
            }
            Token::Comma => {
                items.push(item);
                idx += 1;
            }
            Token::Colon => {
                // `label: expr` — entri default dengan label identifier
                // (mis. `'{s: expr}` dalam assignment pattern / concatenation,
                // LRM §11.6). `item` adalah label (biasanya Ident).
                idx += 1; // lewati ':'
                let (default_expr, default_consumed) = parse_expression(&tokens[idx..])?;
                items.push(default_expr);
                idx += default_consumed;
                if idx >= tokens.len() {
                    return Err(pesan::harap(
                        tokens,
                        idx,
                        "expected '}' closing concatenation",
                    ));
                }
                match &tokens[idx].token {
                    Token::RBrace => break,
                    Token::Comma => idx += 1,
                    other => {
                        return Err(format!(
                            "expected koma atau penutup kurung kurawal pada concatenation, \
                             ditemukan {other:?} @ line {} col {}",
                            tokens[idx].span.line, tokens[idx].span.col
                        ))
                    }
                }
                continue;
            }
            other => {
                return Err(format!(
                    "expected koma atau penutup kurung kurawal pada concatenation, \
                     ditemukan {other:?} @ line {} col {}",
                    tokens[idx].span.line, tokens[idx].span.col
                ))
            }
        }
    }
    if items.is_empty() {
        return Err(pesan::harap(tokens, idx, "concatenation kosong tidak sah"));
    }
    idx += 1; // '}'
    Ok((Expr::Concat { items, span }, idx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sv_lexer::lex;

    fn parse(src: &str) -> Expr {
        let tokens = lex(src).expect("lex");
        let (expr, _) = parse_expression(&tokens).expect("parse");
        expr
    }

    /// Nama identifier, mengabaikan span supaya assertion tidak rapuh.
    /// Span diuji terpisah oleh `ident_menyimpan_span_token`.
    pub(super) fn nama(expr: &Expr) -> &str {
        match expr {
            Expr::Ident { name, .. } => name,
            other => panic!("harus identifier, dapat {other:?}"),
        }
    }

    #[test]
    fn parse_number() {
        assert_eq!(parse("42"), Expr::Number(42));
    }

    #[test]
    fn parse_binary() {
        match parse("a & b") {
            Expr::Binary { op, lhs, rhs, .. } => {
                assert_eq!(op, BinaryOp::And);
                assert_eq!(nama(&lhs), "a");
                assert_eq!(nama(&rhs), "b");
            }
            _ => panic!("expected binary expression"),
        }
    }

    #[test]
    fn concatenation_salah_menampilkan_token_yang_gagal() {
        let tokens = lex("{a b}").expect("lex");
        let error = parse_expression(&tokens).expect_err("concatenation tidak valid");
        assert!(error.contains("expected koma atau penutup"));
        assert!(error.contains("ditemukan Ident(\"b\")"), "{error}");
        assert!(!error.contains("bukan replication"), "{error}");
    }

    #[test]
    fn tambah_kalah_dari_and() {
        // `a & b + c` = `a & (b + c)` karena `+` lebih kuat.
        match parse("a & b + c") {
            Expr::Binary { op, rhs, .. } => {
                assert_eq!(op, BinaryOp::And);
                assert!(matches!(
                    *rhs,
                    Expr::Binary {
                        op: BinaryOp::Add,
                        ..
                    }
                ));
            }
            _ => panic!("expected binary expression"),
        }
    }

    #[test]
    fn rantai_kiri() {
        // `a & b | c` = `(a & b) | c`.
        match parse("a & b | c") {
            Expr::Binary { op, lhs, .. } => {
                assert_eq!(op, BinaryOp::Or);
                assert!(matches!(
                    *lhs,
                    Expr::Binary {
                        op: BinaryOp::And,
                        ..
                    }
                ));
            }
            _ => panic!("expected binary expression"),
        }
    }

    #[test]
    fn banding_dan_geser() {
        assert!(matches!(
            parse("a <= b"),
            Expr::Binary {
                op: BinaryOp::Le,
                ..
            }
        ));
        assert!(matches!(
            parse("a << b"),
            Expr::Binary {
                op: BinaryOp::Shl,
                ..
            }
        ));
        assert!(matches!(
            parse("a == b && c"),
            Expr::Binary {
                op: BinaryOp::LogAnd,
                ..
            }
        ));
    }

    #[test]
    fn geser_aritmetik_diparse_terpisah_dari_logis() {
        // LRM §11.4.10: `>>>` mengisi bit sign, jadi tidak boleh menyatu
        // dengan `>>`. `<<<` identik dengan `<<`.
        assert!(matches!(
            parse("a >>> b"),
            Expr::Binary {
                op: BinaryOp::Sar,
                ..
            }
        ));
        assert!(matches!(
            parse("a <<< b"),
            Expr::Binary {
                op: BinaryOp::Shl,
                ..
            }
        ));
        // Presedensi sama dengan `>>`: `a >>> b + 1` = `a >>> (b + 1)`.
        assert!(matches!(
            parse("a >>> b + 1"),
            Expr::Binary {
                op: BinaryOp::Sar,
                ..
            }
        ));
    }

    #[test]
    fn parse_parenthesized() {
        assert_eq!(nama(&parse("(opcode)")), "opcode");
    }

    // BUG: `AstExpr::Ident` tidak menyimpan span token, sehingga elaborator
    // melaporkan `undefined signal` pada posisi dummy `line 1 col 1` alih-alih
    // menunjuk identifier yang benar (AGENTS.md aturan 3).
    #[test]
    fn ident_menyimpan_span_token() {
        let tokens = lex("  a & b").expect("lex");
        let (expr, _) = parse_expression(&tokens).expect("parse");
        match expr {
            Expr::Binary { lhs, rhs, .. } => {
                let Expr::Ident { span: sl, .. } = *lhs else {
                    panic!("lhs harus identifier");
                };
                let Expr::Ident { span: sr, .. } = *rhs else {
                    panic!("rhs harus identifier");
                };
                let asli_a = tokens
                    .iter()
                    .find(|t| t.token == sv_lexer::token::Token::Ident("a".into()))
                    .expect("token a");
                let asli_b = tokens
                    .iter()
                    .find(|t| t.token == sv_lexer::token::Token::Ident("b".into()))
                    .expect("token b");
                assert_eq!(sl, asli_a.span, "span `a` harus mengikuti tokennya");
                assert_eq!(sr, asli_b.span, "span `b` harus mengikuti tokennya");
                assert_ne!(sl, sv_lexer::span::Span::dummy());
            }
            other => panic!("harus binary, dapat {other:?}"),
        }
    }

    // --- sized literal (BUG-1) ---

    #[test]
    fn sized_literal_astar_memakai_lebar() {
        assert_eq!(
            parse("8'hFF"),
            Expr::Sized {
                value: 0xFF,
                width: 8,
                signed: false,
                unknown_mask: 0,
                zmask: 0,
            }
        );
    }

    #[test]
    fn sized_literal_dalam_ekspresi() {
        match parse("a == 4'd5") {
            Expr::Binary { rhs, .. } => assert_eq!(
                *rhs,
                Expr::Sized {
                    value: 5,
                    width: 4,
                    signed: false,
                    unknown_mask: 0,
                    zmask: 0,
                }
            ),
            _ => panic!("expected binary expression"),
        }
    }

    #[test]
    fn sized_literal_sebagai_case_label() {
        let tokens = lex("8'b1010").unwrap();
        let (label, consumed) = parse_expression(&tokens).unwrap();
        assert_eq!(consumed, 1);
        assert!(matches!(label, Expr::Sized { width: 8, .. }));
    }

    // --- unary & reduction (BUG-3, BUG-4) ---

    #[test]
    fn unary_bitwise_not() {
        match parse("~a") {
            Expr::Unary { op, operand, .. } => {
                assert_eq!(op, UnaryOp::BitNot);
                assert_eq!(nama(&operand), "a");
            }
            _ => panic!("expected unary expression"),
        }
    }

    #[test]
    fn unary_logical_not_dan_negasi() {
        assert!(matches!(
            parse("!a"),
            Expr::Unary {
                op: UnaryOp::LogNot,
                ..
            }
        ));
        assert!(matches!(
            parse("-a"),
            Expr::Unary {
                op: UnaryOp::BitNeg,
                ..
            }
        ));
    }

    #[test]
    fn unary_plus_adalah_identitas() {
        assert_eq!(nama(&parse("+a")), "a");
    }

    #[test]
    fn reduction_satu_karakter() {
        for (src, expected) in [
            ("&a", UnaryOp::RedAnd),
            ("|a", UnaryOp::RedOr),
            ("^a", UnaryOp::RedXor),
        ] {
            match parse(src) {
                Expr::Unary { op, .. } => assert_eq!(op, expected, "sumber {src}"),
                other => panic!("sumber {src} menghasilkan {other:?}"),
            }
        }
    }

    #[test]
    fn reduction_dua_karakter() {
        for (src, expected) in [
            ("~&a", UnaryOp::RedNand),
            ("~|a", UnaryOp::RedNor),
            ("~^a", UnaryOp::RedXnor),
        ] {
            match parse(src) {
                Expr::Unary { op, .. } => assert_eq!(op, expected, "sumber {src}"),
                other => panic!("sumber {src} menghasilkan {other:?}"),
            }
        }
    }

    #[test]
    fn reduction_dua_karakter_bukan_nesting() {
        // `~^a` adalah satu operator XNOR atas `a`, bukan `~(^a)`.
        match parse("~^a") {
            Expr::Unary { op, operand, .. } => {
                assert_eq!(op, UnaryOp::RedXnor);
                assert_eq!(nama(&operand), "a");
            }
            other => panic!("sumber menghasilkan {other:?}"),
        }
    }

    #[test]
    fn reduction_dua_karakter_konsumsi_dua_token() {
        // Bila hanya satu token yang dilewati, `4` akan tertinggal dan `a`
        // tak akan ikut ter konsumsi sebagai operand.
        let tokens = lex("~^4'b0111").unwrap();
        let (expr, consumed) = parse_expression(&tokens).unwrap();
        assert_eq!(consumed, tokens.len(), "harus mengonsumsi semua token");
        match expr {
            Expr::Unary { op, operand, .. } => {
                assert_eq!(op, UnaryOp::RedXnor);
                assert!(matches!(
                    *operand,
                    Expr::Sized {
                        value: 7,
                        width: 4,
                        ..
                    }
                ));
            }
            other => panic!("sumber menghasilkan {other:?}"),
        }
    }

    #[test]
    fn unary_kuat_lebih_dari_binary() {
        // `~a & b` = `(~a) & b`.
        match parse("~a & b") {
            Expr::Binary { op, lhs, .. } => {
                assert_eq!(op, BinaryOp::And);
                assert!(matches!(
                    *lhs,
                    Expr::Unary {
                        op: UnaryOp::BitNot,
                        ..
                    }
                ));
            }
            _ => panic!("expected binary expression"),
        }
    }

    #[test]
    fn tilde_bukan_reduksi_bila_tanpa_operan_bitwise() {
        // `~a` harus bitwise not, bukan reduction NAND.
        match parse("~a") {
            Expr::Unary { op, .. } => assert_eq!(op, UnaryOp::BitNot),
            _ => panic!("expected unary expression"),
        }
    }

    // --- ternary (BUG-5) ---

    #[test]
    fn ternary_kodusial_kecil() {
        match parse("a ? 8'hFF : 8'h00") {
            Expr::Ternary {
                condition,
                when_true,
                when_false,
                ..
            } => {
                assert_eq!(nama(&condition), "a");
                assert!(matches!(*when_true, Expr::Sized { value: 0xFF, .. }));
                assert!(matches!(*when_false, Expr::Sized { value: 0x00, .. }));
            }
            other => panic!("expected ternary, dapat {other:?}"),
        }
    }

    #[test]
    fn ternary_kalah_dari_binary() {
        // `a + b ? c : d` harus parse `(a + b) ? c : d`.
        match parse("a + b ? c : d") {
            Expr::Ternary { condition, .. } => assert!(matches!(
                *condition,
                Expr::Binary {
                    op: BinaryOp::Add,
                    ..
                }
            )),
            other => panic!("expected ternary, dapat {other:?}"),
        }
    }

    #[test]
    fn ternary_nested_sebagai_cabang() {
        match parse("a ? b ? 1 : 2 : 3") {
            Expr::Ternary { when_true, .. } => assert!(matches!(*when_true, Expr::Ternary { .. })),
            other => panic!("expected nested ternary, dapat {other:?}"),
        }
    }

    // --- select (BUG-6) ---

    #[test]
    fn bit_select_msb_sama_lsb() {
        match parse("a[0]") {
            Expr::Select { base, msb, lsb, .. } => {
                assert_eq!(nama(&base), "a");
                assert_eq!((msb, lsb), (0, 0));
            }
            other => panic!("expected select, dapat {other:?}"),
        }
    }

    #[test]
    fn part_select_msb_dan_lsb() {
        match parse("a[7:4]") {
            Expr::Select { msb, lsb, .. } => assert_eq!((msb, lsb), (7, 4)),
            other => panic!("expected select, dapat {other:?}"),
        }
    }

    #[test]
    fn select_dalam_ekspresi_binary() {
        match parse("a[3:0] + b") {
            Expr::Binary { op, lhs, .. } => {
                assert_eq!(op, BinaryOp::Add);
                assert!(matches!(*lhs, Expr::Select { .. }));
            }
            other => panic!("expected binary, dapat {other:?}"),
        }
    }

    #[test]
    fn select_bertumpuk_konsumsi_semua() {
        let tokens = lex("a[3:0][1]").unwrap();
        let (_, consumed) = parse_expression(&tokens).unwrap();
        assert_eq!(consumed, tokens.len());
    }

    #[test]
    fn indeks_non_literal_jadi_indeks_dinamis() {
        // LRM §7.8: `a[i]` dengan `i` non-konstanta sah untuk dibaca. Dulu
        // parser menolaknya dengan "indeks harus literal", yang membuat
        // register file dengan indeks variabel mustahil dipakai.
        let tokens = lex("a[W]").unwrap();
        let (expr, _) = parse_expression(&tokens).expect("parse");
        match expr {
            Expr::IndexDynamic { base, index, .. } => {
                assert!(matches!(*base, Expr::Ident { .. }));
                assert!(matches!(*index, Expr::Ident { .. }));
            }
            other => panic!("expected IndexDynamic, dapat {other:?}"),
        }
    }

    #[test]
    fn indeks_selalu_konstan_tetap_select() {
        // Bentuk konstanta harus tetap `Select` supaya irisan statis dan
        // pemetaan array unpacked di elaborator tetap terpakai.
        let tokens = lex("a[3]").unwrap();
        let (expr, _) = parse_expression(&tokens).expect("parse");
        assert!(matches!(expr, Expr::Select { msb: 3, lsb: 3, .. }));
    }

    #[test]
    fn part_select_dengan_batas_dinamis_ditolak() {
        // Batas dinamis sekarang menghasilkan SelectDynamic (tidak error).
        let tokens = lex("a[W:3]").unwrap();
        let (expr, _) = parse_expression(&tokens).expect("parse");
        assert!(
            matches!(expr, Expr::SelectDynamic { .. }),
            "harus SelectDynamic, dapat {expr:?}"
        );
    }

    // Bug: `a[` membuat `parse_select_index` dipanggil dengan slice kosong lalu
    // `&tokens[0..1]` panic. `parse_expression` adalah API publik, jadi slice
    // terpotong harus jadi error, bukan crash.
    #[test]
    fn kurung_siku_terbuka_tidak_panic() {
        for src in ["a[", "f(a[", "a[3", "a[b"] {
            let tokens = lex(src).unwrap();
            assert!(
                parse_expression(&tokens).is_err(),
                "{src} harus error, bukan panic"
            );
        }
    }

    // Bug: `a[W-1:0]` — idiom RTL paling umum — salah rute ke jalur indeks
    // dinamis karena titik dua dideteksi hanya di posisi token kedua, lalu
    // gagal dengan pesan "expected ']'" yang tidak masuk akal.
    #[test]
    fn part_select_dengan_batas_ekspresi_pesan_jelas() {
        // Batas ekspresi menghasilkan SelectDynamic (tidak error).
        for src in ["a[W-1:0]", "a[N-1:0]", "a[i+1:j+1]", "a[3:0][W-1:0]"] {
            let tokens = lex(src).unwrap();
            let (expr, _) = parse_expression(&tokens).expect("parse");
            assert!(
                matches!(expr, Expr::SelectDynamic { .. }),
                "{src} harus SelectDynamic, dapat {expr:?}"
            );
        }
    }

    // Bug: `a[3:]` didiagnosis "batas dinamis" padahal batasnya kosong, dan
    // `a[:3]`/`a[]` membocorkan error internal `parse_expression`.
    #[test]
    fn batas_kosong_didiagnosis_sebagai_batas_kosong() {
        for (src, marinade) in [
            ("a[3:]", "batas atas kosong"),
            ("a[:3]", "batas bawah kosong"),
            ("a[:]", "batas bawah kosong"),
            ("a[]", "kosong"),
        ] {
            let tokens = lex(src).unwrap();
            let err = parse_expression(&tokens).expect_err("{src} harus error");
            assert!(err.contains(marinade), "{src} dapat pesan salah: {err}");
        }
    }

    // Bug: `a[*]` bocorkan error internal lexer/parser, bukan "belum didukung".
    // Indexed part-select `a[b +: 4]` / `a[b -: 4]` (LRM §7.8) sekarang didukung.
    #[test]
    fn bentuk_indeks_lain_didiagnosis_sebagai_belum_dukung() {
        // `a[*]` masih harus error (wildcard indeks belum didukung di seleksi).
        let tokens = lex("a[*]").unwrap();
        let err = parse_expression(&tokens).expect_err("a[*] harus error");
        assert!(
            err.contains("belum didukung"),
            "a[*] dapat pesan tak berguna: {err}"
        );

        // Indexed part-select sekarang didukung, bukan error.
        for src in ["a[b +: 4]", "a[b -: 4]", "a[7 +: 4]"] {
            let tokens = lex(src).unwrap();
            let (expr, _) = parse_expression(&tokens).expect("{src} harus parse");
            assert!(
                matches!(expr, Expr::SelectDynamic { .. }),
                "{src} harus SelectDynamic, dapat {expr:?}"
            );
        }
    }

    // Part-select konstan asli harus tetap jalan setelah parse_select_index
    // ditulis ulang berbasis pemindaian sampai `]`.
    #[test]
    fn part_select_konstan_tetap_diparse_setelah_rewrite() {
        for (src, msb, lsb) in [
            ("a[3:0]", 3, 0),
            ("a[7:4]", 7, 4),
            ("a[8'hF:8'h0]", 15, 0),
            ("a[3:0][1]", 3, 0),
        ] {
            let tokens = lex(src).unwrap();
            let (expr, _) = parse_expression(&tokens).unwrap_or_else(|e| panic!("{src}: {e}"));
            // Bentuk bertumpuk: sel yang pertama yang ada `Select`/`IndexDynamic`.
            let found = contains_select(&expr, msb, lsb);
            assert!(found, "{src} tidak menghasilkan Select({msb},{lsb})");
        }
    }

    ///Telusuri pohon expr mencari `Select` dengan batas tertentu (nested select).
    fn contains_select(expr: &Expr, msb: u32, lsb: u32) -> bool {
        match expr {
            Expr::Select {
                base,
                msb: m,
                lsb: l,
                ..
            } => (*m == msb && *l == lsb) || contains_select(base, msb, lsb),
            Expr::IndexDynamic { base, .. } => contains_select(base, msb, lsb),
            Expr::Binary { lhs, rhs, .. } => {
                contains_select(lhs, msb, lsb) || contains_select(rhs, msb, lsb)
            }
            Expr::Concat { items, .. } => items.iter().any(|i| contains_select(i, msb, lsb)),
            _ => false,
        }
    }

    // Bug: `closing` dicari sebagai `]` PERTAMA tanpa memperhitungkan kedalaman,
    // sehingga `a[b[0]]` terpotong di `]` milik `b[0]` dan gagal dengan pesan
    // "expected ']' closing select" — bentuk SV yang sah.
    #[test]
    fn kurung_siku_bersarang_dalam_indeks_diterima() {
        for src in ["a[b[0]]", "a[b[0]][1]", "a[b[1]][2:0]"] {
            let tokens = lex(src).unwrap();
            parse_expression(&tokens).unwrap_or_else(|e| panic!("{src} harus sah: {e}"));
        }
    }

    #[test]
    fn indeks_dengan_panggilan_fungsi_yang_mengindeks_sah() {
        let tokens = lex("a[f(b[3])]").unwrap();
        let (expr, _) = parse_expression(&tokens).expect("a[f(b[3])] harus sah");
        match expr {
            Expr::IndexDynamic { base, index, .. } => {
                assert!(matches!(*base, Expr::Ident { .. }), "base: {base:?}");
                assert!(
                    matches!(*index, Expr::FunctionCall { .. }),
                    "index harus FunctionCall: {index:?}"
                );
            }
            other => panic!("expected IndexDynamic, dapat {other:?}"),
        }
    }

    // Bug: `a[` (kurung tak tertutup) melaporkan "seleksi kosong `[]`" karena
    // `closing` jatuh ke `tokens.len()`. Dua kondisi berbeda butuh pesan beda.
    #[test]
    fn kurung_siku_terbuka_bukan_seleksi_kosong() {
        for src in ["a[", "f(a[", "a[b"] {
            let tokens = lex(src).unwrap();
            let err = parse_expression(&tokens).expect_err("{src} harus error");
            assert!(
                err.contains("']'"),
                "{src} salah dilaporkan sebagai seleksi kosong: {err}"
            );
        }
    }

    // Bug: `a[1'bx]` dilipat jadi `Select` dengan indeks 0 karena
    // `indeks_konstan` mengabaikan `unknown_mask`/`zmask`, sehingga bit 0
    // terpilih diam-diam. Indeks tak diketahui harus lewat jalur runtime
    // (bukan irisan statis) supaya LRM §7.8 bisa memberi `X`.
    #[test]
    fn indeks_dengan_literal_x_bukan_select_konstan() {
        for src in ["a[1'bx]", "a[4'bx]", "a[2'bz]", "a[1'bz]"] {
            let tokens = lex(src).unwrap();
            let (expr, _) = parse_expression(&tokens).unwrap_or_else(|e| panic!("{src}: {e}"));
            assert!(
                matches!(expr, Expr::IndexDynamic { .. }),
                "{src} harus jadi IndexDynamic, dapat {expr:?}"
            );
        }
    }

    // Part-select dengan batas `x` juga bukan irisan statis, jadi
    // menghasilkan SelectDynamic.
    #[test]
    fn part_select_dengan_batas_x_bukan_select_konstan() {
        let tokens = lex("a[3:1'bx]").unwrap();
        let (expr, _) = parse_expression(&tokens).expect("parse");
        assert!(
            matches!(expr, Expr::SelectDynamic { .. }),
            "harus SelectDynamic, dapat {expr:?}"
        );
    }

    #[test]
    fn select_tidak_tertutup_ditolak() {
        let tokens = lex("a[3:0").unwrap();
        assert!(parse_expression(&tokens).is_err());
    }
}

#[cfg(test)]
mod brace_tests {
    use super::tests::nama;
    use super::*;
    use sv_lexer::lex;

    fn parse(src: &str) -> Expr {
        let tokens = lex(src).expect("lex");
        let (expr, _) = parse_expression(&tokens).expect("parse");
        expr
    }

    #[test]
    fn concat_dua_item() {
        match parse("{a, b}") {
            Expr::Concat { items, .. } => {
                assert_eq!(items.len(), 2);
                assert_eq!(nama(&items[0]), "a");
                assert_eq!(nama(&items[1]), "b");
            }
            other => panic!("expected concat, dapat {other:?}"),
        }
    }

    #[test]
    fn concat_tiga_item_dengan_literal() {
        match parse("{a, 2'b10, b}") {
            Expr::Concat { items, .. } => {
                assert_eq!(items.len(), 3);
                assert!(matches!(items[1], Expr::Sized { width: 2, .. }));
            }
            other => panic!("expected concat, dapat {other:?}"),
        }
    }

    #[test]
    fn concat_dalam_ekspresi_binary() {
        match parse("{a, b} + 1") {
            Expr::Binary { op, lhs, .. } => {
                assert_eq!(op, BinaryOp::Add);
                assert!(matches!(*lhs, Expr::Concat { .. }));
            }
            other => panic!("expected binary, dapat {other:?}"),
        }
    }

    #[test]
    fn replikasi_sekali() {
        match parse("{2{a}}") {
            Expr::Replicate { count, value, .. } => {
                // Count kini ekspresi, bukan literal: `{W{1'b1}}` harus bisa
                // diparse dan nilainya di-resolve elaborator.
                assert!(matches!(*count, Expr::Number(2)), "count: {count:?}");
                assert_eq!(nama(&value), "a");
            }
            other => panic!("expected replicate, dapat {other:?}"),
        }
    }

    #[test]
    fn replikasi_dengan_literal_berukuran() {
        match parse("{4{8'hFF}}") {
            Expr::Replicate { count, value, .. } => {
                assert!(matches!(*count, Expr::Number(4)), "count: {count:?}");
                assert!(matches!(*value, Expr::Sized { width: 8, .. }));
            }
            other => panic!("expected replicate, dapat {other:?}"),
        }
    }

    #[test]
    fn replikasi_dengan_count_berupa_identifier() {
        // BUG-9: `{W{1'b1}}` dengan `W` parameter modul adalah idiom RTL paling
        // umum. Dulu `W` tidak dikenali sebagai count sehingga `{W, 1'b1}`
        // dibaca sebagai concatenation — nilai yang salah tanpa error apa pun.
        match parse("{W{1'b1}}") {
            Expr::Replicate { count, value, .. } => {
                assert_eq!(nama(&count), "W");
                // Operandnya literal sized, bukan identifier.
                assert!(
                    matches!(*value, Expr::Sized { width: 1, .. }),
                    "operand: {value:?}"
                );
            }
            other => panic!("expected replicate, dapat {other:?}"),
        }
    }

    #[test]
    fn replikasi_dengan_count_berupa_ekspresi() {
        // Count boleh ekspresi konstanta apa pun (LRM §11.8.2).
        match parse("{W*2{1'b0}}") {
            Expr::Replicate { count, .. } => assert!(matches!(*count, Expr::Binary { .. })),
            other => panic!("expected replicate, dapat {other:?}"),
        }
    }

    #[test]
    fn concatenation_dengan_tanda_kurawal_tidak_berubah() {
        // `{a, b}` tetap concatenation — `find_lbrace` tidak boleh salah
        // menganggapnya replikasi.
        match parse("{a, b}") {
            Expr::Concat { items, .. } => assert_eq!(items.len(), 2),
            other => panic!("expected concat, dapat {other:?}"),
        }
    }

    #[test]
    fn replikasi_konsumsi_seluruh_token() {
        let tokens = lex("{3{2'b10}}").unwrap();
        let (_, consumed) = parse_expression(&tokens).unwrap();
        assert_eq!(consumed, tokens.len());
    }

    #[test]
    fn concat_konsumsi_seluruh_token() {
        let tokens = lex("{a, b, c}").unwrap();
        let (_, consumed) = parse_expression(&tokens).unwrap();
        assert_eq!(consumed, tokens.len());
    }

    #[test]
    fn concat_kosong_ditolak() {
        let tokens = lex("{}").unwrap();
        assert!(parse_expression(&tokens).is_err());
    }

    #[test]
    fn concat_tidak_tertutup_ditolak() {
        let tokens = lex("{a, b").unwrap();
        assert!(parse_expression(&tokens).is_err());
    }

    #[test]
    fn replikasi_nol_diterima_parser_ditolak_elaborator() {
        // Count kini ekspresi, jadi `0` tidak bisa diperiksa di parser lagi —
        // `0{a}` bisa saja bernilai nol setelah parameter di-resolve.
        // Pemeriksaan nihil ada di elaborator (lihat `assign_conv_test`/
        // test elaborator untuk rejection-nya).
        let tokens = lex("{0{a}}").unwrap();
        let (expr, _) = parse_expression(&tokens).expect("parser menerima count 0");
        assert!(matches!(expr, Expr::Replicate { .. }));
    }

    #[test]
    fn time_diparse_sebagai_ekspresi() {
        // LRM §20: `$time` system function yang bernilai waktu simulasi.
        let tokens = lex("$time").unwrap();
        let (expr, _) = parse_expression(&tokens).expect("parse");
        assert!(matches!(expr, Expr::SystemTime { .. }));
    }

    #[test]
    fn time_bisa_dijumlahkan_dengan_konstanta() {
        let tokens = lex("$time + 5").unwrap();
        let (expr, _) = parse_expression(&tokens).expect("parse");
        match expr {
            Expr::Binary { lhs, rhs, .. } => {
                assert!(matches!(*lhs, Expr::SystemTime { .. }));
                assert_eq!(*rhs, Expr::Number(5));
            }
            other => panic!("dapat {:?}", other),
        }
    }

    #[test]
    fn system_task_panggilan_sebagai_ekspresi() {
        // LRM §20: system task boleh dipakai sebagai ekspresi, misal
        // `$value$plusargs({...}, ...)` di kondisi `if`.
        let tokens = lex(r#"$value$plusargs({plusarg_name, "=%s"}, log_file_path)"#).unwrap();
        let (expr, _) = parse_expression(&tokens).expect("parse");
        match expr {
            Expr::FunctionCall { name, args, .. } => {
                assert_eq!(name, "$value$plusargs");
                assert_eq!(args.len(), 2);
            }
            other => panic!("expected function call, dapat {other:?}"),
        }
    }
}
