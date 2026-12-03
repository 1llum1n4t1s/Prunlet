//! POSIX シェルの構文を brush-parser の型付き AST で巡回し、単純コマンドを判定表（`command.rs`）へ渡す。
//! 構文を読めない入力と入れ子が深すぎる入力は、検査せずに拒否する。
mod brace;
pub mod escape;
pub mod nested;
mod stdin;
pub mod word;

use super::command::{basename, check_command, check_comspec, check_comspec_builtin};
use super::model::{Arg, Ctx, Interp, MAX_DEPTH, MAX_NESTING, Reason, SENT, Stdin, Verdict, cat};
use brace::expand_braces;
use brush_parser::ast::*;
use brush_parser::{Parser, ParserOptions};
use std::io::Cursor;
use stdin::{last_stdin, stdout_of};
use word::{Vars, eval_word, text_subs};

/// 値を持ち越す宣言コマンド（引数の `X=v` が変数として残る）
const DECLARE: &[&str] = &["export", "local", "declare", "typeset", "readonly"];

/// 巡回の状態。コマンド置換・ラッパー本文へは複製して引き継ぐ。
#[derive(Clone, Default)]
pub struct State {
    /// 定数伝播の変数表
    pub vars: Vars,
    /// 条件分岐・ループ・サブシェル・パイプラインの中にいる深さ。0 のときだけ代入を静的な値として記録する
    pub nested: u32,
    /// 今のコマンドが受け取る標準入力
    pub stdin: Stdin,
    /// 直前に処理したコマンドの標準出力の見積もり
    pub out: Stdin,
    /// `time` 付きパイプラインの先頭の要素を処理中か
    pub timed: bool,
}

/// POSIX の本文を検査する（最上位）
pub fn check(cx: &mut Ctx, src: &str) -> Verdict {
    check_script(cx, src, 0, State::default())
}

/// 入れ子の本文（ラッパー・コマンド置換・here 本文）を、与えた状態で検査する
pub fn check_script(cx: &mut Ctx, src: &str, depth: u32, st: State) -> Verdict {
    cx.within(Interp::Posix, |cx| {
        prescreen(cx, src, depth)?;
        let mut parser = Parser::new(Cursor::new(src.to_string()), &ParserOptions::default());
        let Ok(program) = parser.parse_program() else {
            return cx.deny(cat::SYNTAX, "P1", src);
        };
        Walk { cx, st, depth }.program(&program)
    })
}

/// 構文解析の前に、解析器が安全に読めない入力を拒否する。スタック溢れは捕まえられないため、生の文字列で数える。
/// 検査順は「深さ → 入れ子 → SENT（U+E000）」。深すぎる入力は、番兵の有無より先に深さの拒否として数える。
fn prescreen(cx: &Ctx, src: &str, depth: u32) -> Verdict {
    if depth > MAX_DEPTH {
        return cx.deny(cat::DEPTH, "P9", depth.to_string());
    }
    if nesting_peak(src) > MAX_NESTING {
        return cx.deny(
            cat::DEPTH,
            "P9",
            format!("nesting deeper than {MAX_NESTING}"),
        );
    }
    if src.contains(SENT) {
        return cx.deny(cat::SYNTAX, "P1", "reserved character U+E000");
    }
    Ok(())
}

/// 括弧と複合コマンドの開閉を引用符を考えずに数えた、入れ子の最大値（過大に見積もる側へ倒す）
fn nesting_peak(src: &str) -> usize {
    let brackets = peak(src.chars().map(bracket_delta));
    let keywords = peak(
        src.split(|c: char| !c.is_ascii_alphanumeric())
            .map(keyword_delta),
    );
    brackets.max(keywords)
}

fn peak(deltas: impl Iterator<Item = i64>) -> usize {
    let (_, max) = deltas.fold((0i64, 0i64), |(cur, max), d| {
        let next = (cur + d).max(0);
        (next, max.max(next))
    });
    max as usize
}

fn bracket_delta(c: char) -> i64 {
    match c {
        '(' | '{' | '[' => 1,
        ')' | '}' | ']' => -1,
        _ => 0,
    }
}

fn keyword_delta(w: &str) -> i64 {
    match w {
        "if" | "while" | "until" | "case" | "for" | "select" => 1,
        "fi" | "done" | "esac" => -1,
        _ => 0,
    }
}

/// `>&-word` の形の複製先（先頭が `-` で後ろに続きがある）の後ろの部分。bash は「標準出力を閉じて word を実行」と読む。
fn glued_close(s: &SimpleCommand) -> Option<String> {
    let mut items = s
        .prefix
        .iter()
        .flat_map(|p| p.0.iter())
        .chain(s.suffix.iter().flat_map(|x| x.0.iter()));
    items.find_map(|it| match it {
        CommandPrefixOrSuffixItem::IoRedirect(IoRedirect::File(
            _,
            IoFileRedirectKind::DuplicateOutput | IoFileRedirectKind::DuplicateInput,
            IoFileRedirectTarget::Duplicate(w),
        )) => w
            .value
            .strip_prefix('-')
            .filter(|t| !t.is_empty())
            .map(str::to_string),
        _ => None,
    })
}

/// 単純コマンドの語・プロセス置換・リダイレクトの集まり
#[derive(Default)]
struct Parts<'a> {
    args: Vec<Arg>,
    psubs: Vec<(usize, bool, &'a SubshellCommand)>,
    redirs: Vec<&'a IoRedirect>,
}

struct Walk<'a, 'b> {
    cx: &'a mut Ctx<'b>,
    st: State,
    depth: u32,
}

impl<'a, 'b> Walk<'a, 'b> {
    fn program(&mut self, p: &Program) -> Verdict {
        p.complete_commands.iter().try_for_each(|l| self.list(l))
    }

    fn list(&mut self, l: &CompoundList) -> Verdict {
        l.0.iter().try_for_each(|item| self.and_or(&item.0))
    }

    /// `&&`・`||` の連鎖は条件分岐として数えない（変数が単一の静的値だけを取る前提を保つ）
    fn and_or(&mut self, a: &AndOrList) -> Verdict {
        self.pipeline(&a.first)?;
        a.additional.iter().try_for_each(|x| match x {
            AndOr::And(p) | AndOr::Or(p) => self.pipeline(p),
        })
    }

    fn nest(&mut self, f: impl FnOnce(&mut Self) -> Verdict) -> Verdict {
        self.st.nested += 1;
        let r = f(self);
        self.st.nested -= 1;
        r
    }

    /// パイプラインの各要素は、前の要素の標準出力の見積もりを標準入力として受け取る
    fn pipeline(&mut self, p: &Pipeline) -> Verdict {
        let multi = p.seq.len() > 1;
        let base = self.st.stdin.clone();
        let mut cur = base.clone();
        let mut res = Ok(());
        for (i, el) in p.seq.iter().enumerate() {
            self.st.stdin = cur.clone();
            self.st.out = Stdin::Dyn;
            self.st.timed = p.timed.is_some() && i == 0;
            res = if multi {
                self.nest(|w| w.command(el))
            } else {
                self.command(el)
            };
            self.st.timed = false;
            cur = self.st.out.clone();
            if res.is_err() {
                break;
            }
        }
        self.st.stdin = base;
        self.st.out = cur;
        res
    }

    fn command(&mut self, c: &Command) -> Verdict {
        match c {
            Command::Simple(s) => self.simple(s),
            Command::Compound(cc, r) => self.compound_with(cc, r.as_ref()),
            Command::Function(f) => self.nest(|w| {
                w.word(&f.fname)?;
                w.compound_with(&f.body.0, f.body.1.as_ref())
            }),
        }
    }

    /// 複合コマンド。最後の入力リダイレクトが、本体の標準入力になる。
    fn compound_with(&mut self, c: &CompoundCommand, r: Option<&RedirectList>) -> Verdict {
        let redirs: Vec<&IoRedirect> = r.map_or(vec![], |l| l.0.iter().collect());
        let saved = self.st.stdin.clone();
        if let Some(s) = last_stdin(&redirs, &self.st.vars) {
            self.st.stdin = s;
        }
        let res = self
            .compound(c)
            .and_then(|_| redirs.iter().try_for_each(|x| self.redirect(x)));
        self.st.stdin = saved;
        self.st.out = Stdin::Dyn;
        res
    }

    fn compound(&mut self, c: &CompoundCommand) -> Verdict {
        match c {
            CompoundCommand::Arithmetic(a) => self.arith(&a.expr),
            CompoundCommand::ArithmeticForClause(f) => self.nest(|w| w.arith_for(f)),
            CompoundCommand::BraceGroup(b) => self.list(&b.list),
            CompoundCommand::Subshell(s) => self.nest(|w| w.list(&s.list)),
            CompoundCommand::ForClause(f) => self.for_clause(f),
            CompoundCommand::CaseClause(c) => self.nest(|w| w.case_clause(c)),
            CompoundCommand::IfClause(i) => self.nest(|w| w.if_clause(i)),
            CompoundCommand::WhileClause(l) | CompoundCommand::UntilClause(l) => {
                self.nest(|w| w.list(&l.0).and_then(|_| w.list(&l.1.list)))
            }
            CompoundCommand::Coprocess(c) => self.nest(|w| w.command(&c.body)),
            CompoundCommand::ExtendedTest(t) => self.ext_test(&t.expr),
        }
    }

    fn arith_for(&mut self, f: &ArithmeticForClauseCommand) -> Verdict {
        for e in [&f.initializer, &f.condition, &f.updater]
            .into_iter()
            .flatten()
        {
            self.arith(e)?;
        }
        self.list(&f.body.list)
    }

    fn for_clause(&mut self, f: &ForClauseCommand) -> Verdict {
        check_comspec(self.cx, &f.variable_name, None)?;
        self.taint(&f.variable_name);
        self.nest(|w| {
            f.values.iter().flatten().try_for_each(|v| w.word(v))?;
            w.list(&f.body.list)
        })
    }

    fn case_clause(&mut self, c: &CaseClauseCommand) -> Verdict {
        self.word(&c.value)?;
        for item in &c.cases {
            item.patterns.iter().try_for_each(|p| self.word(p))?;
            item.cmd.iter().try_for_each(|l| self.list(l))?;
        }
        Ok(())
    }

    fn if_clause(&mut self, i: &IfClauseCommand) -> Verdict {
        self.list(&i.condition)?;
        self.list(&i.then)?;
        for e in i.elses.iter().flatten() {
            e.condition.iter().try_for_each(|l| self.list(l))?;
            self.list(&e.body)?;
        }
        Ok(())
    }

    fn ext_test(&mut self, e: &ExtendedTestExpr) -> Verdict {
        match e {
            ExtendedTestExpr::And(a, b) | ExtendedTestExpr::Or(a, b) => {
                self.ext_test(a).and_then(|_| self.ext_test(b))
            }
            ExtendedTestExpr::Not(a) | ExtendedTestExpr::Parenthesized(a) => self.ext_test(a),
            ExtendedTestExpr::UnaryTest(_, w) => self.word(w),
            ExtendedTestExpr::BinaryTest(_, a, b) => self.word(a).and_then(|_| self.word(b)),
        }
    }

    /// 算術式の文字列の中のコマンド置換
    fn arith(&mut self, e: &UnexpandedArithmeticExpr) -> Verdict {
        self.subs(&text_subs(&e.value))
    }

    fn word(&mut self, w: &Word) -> Verdict {
        self.arg_of(&w.value).map(|_| ())
    }

    /// 語を評価し、中のコマンド置換を検査する
    fn arg_of(&mut self, raw: &str) -> Result<Arg, Reason> {
        let ev = eval_word(raw, &self.st.vars);
        self.subs(&ev.subs)?;
        Ok(ev.arg)
    }

    fn subs(&mut self, subs: &[String]) -> Verdict {
        for s in subs {
            check_script(self.cx, s, self.depth, self.st.clone())?;
        }
        Ok(())
    }

    fn taint(&mut self, name: &str) {
        self.st.vars.insert(name.to_string(), None);
    }

    /// 代入を定数伝播へ記録する。入れ子の中・再代入で値が変わる・動的な値は「決められない」にする
    fn record(&mut self, name: &str, val: Option<String>) {
        let Some(v) = val.filter(|_| self.st.nested == 0) else {
            return self.taint(name);
        };
        match self.st.vars.get(name) {
            None => {
                self.st.vars.insert(name.to_string(), Some(v));
            }
            Some(Some(old)) if *old == v => {}
            Some(_) => self.taint(name),
        }
    }

    fn assign(&mut self, a: &Assignment, persist: bool) -> Verdict {
        let name = match &a.name {
            AssignmentName::VariableName(n) | AssignmentName::ArrayElementName(n, _) => n,
        };
        match (&a.name, &a.value) {
            (AssignmentName::VariableName(_), AssignmentValue::Scalar(w)) => {
                let arg = self.arg_of(&w.value)?;
                // `start` が実行する `$COMSPEC` を cmd 以外へ差し替える代入は拒否する（C8）
                check_comspec(self.cx, name, arg.value.as_deref())?;
                if persist {
                    self.record(name, if a.append { None } else { arg.value });
                }
                Ok(())
            }
            (_, AssignmentValue::Scalar(w)) => self.word(w),
            (_, AssignmentValue::Array(items)) => {
                self.taint(name);
                items
                    .iter()
                    .try_for_each(|(k, v)| k.iter().chain([v]).try_for_each(|w| self.word(w)))
            }
        }
    }

    fn redirect(&mut self, r: &IoRedirect) -> Verdict {
        match r {
            IoRedirect::HereDocument(_, h) if h.requires_expansion => {
                self.subs(&text_subs(&h.doc.value))
            }
            IoRedirect::HereDocument(..) => Ok(()),
            IoRedirect::HereString(_, w) | IoRedirect::OutputAndError(w, _) => self.word(w),
            IoRedirect::File(_, _, t) => self.redirect_target(t),
        }
    }

    fn redirect_target(&mut self, t: &IoFileRedirectTarget) -> Verdict {
        match t {
            IoFileRedirectTarget::Filename(w) | IoFileRedirectTarget::Duplicate(w) => self.word(w),
            IoFileRedirectTarget::Fd(_) => Ok(()),
            // `>(…)` への出力の中身は静的に決められない
            IoFileRedirectTarget::ProcessSubstitution(k, sc) => self
                .psub_walk(matches!(k, ProcessSubstitutionKind::Write), sc, &Stdin::Dyn)
                .map(|_| ()),
        }
    }

    /// プロセス置換の中を検査し、`<(…)` なら出力の見積もりを返す。`>(…)` の標準入力は outer
    fn psub_walk(
        &mut self,
        is_write: bool,
        sc: &SubshellCommand,
        outer: &Stdin,
    ) -> Result<Option<Stdin>, Reason> {
        let single = sc.list.0.len() == 1 && sc.list.0[0].0.additional.is_empty();
        let saved = (self.st.stdin.clone(), self.st.out.clone());
        self.st.stdin = if is_write { outer.clone() } else { Stdin::None };
        self.st.out = Stdin::Dyn;
        let r = self.list(&sc.list);
        let out = if single {
            self.st.out.clone()
        } else {
            Stdin::Dyn
        };
        (self.st.stdin, self.st.out) = saved;
        r?;
        Ok((!is_write).then_some(out))
    }

    fn expand(&self, raw: &str) -> Result<Vec<String>, Reason> {
        match expand_braces(raw) {
            Some(v) => Ok(v),
            None => self.cx.deny(cat::DYN_NAME, "P5", "brace expansion limit"),
        }
    }

    fn prefix_item<'c>(
        &mut self,
        it: &'c CommandPrefixOrSuffixItem,
        persist: bool,
        redirs: &mut Vec<&'c IoRedirect>,
    ) -> Verdict {
        match it {
            CommandPrefixOrSuffixItem::AssignmentWord(a, _) => self.assign(a, persist),
            CommandPrefixOrSuffixItem::IoRedirect(r) => {
                redirs.push(r);
                self.redirect(r)
            }
            _ => Ok(()),
        }
    }

    fn suffix_item<'c>(
        &mut self,
        it: &'c CommandPrefixOrSuffixItem,
        decl: bool,
        p: &mut Parts<'c>,
    ) -> Verdict {
        match it {
            CommandPrefixOrSuffixItem::Word(w) => {
                for x in self.expand(&w.value)? {
                    p.args.push(self.arg_of(&x)?);
                }
                Ok(())
            }
            CommandPrefixOrSuffixItem::AssignmentWord(a, w) => {
                self.assign(a, decl)?;
                p.args.push(self.arg_of(&w.value)?);
                Ok(())
            }
            CommandPrefixOrSuffixItem::ProcessSubstitution(k, sc) => {
                p.psubs.push((
                    p.args.len(),
                    matches!(k, ProcessSubstitutionKind::Write),
                    sc,
                ));
                p.args.push(Arg {
                    value: Some("/dev/fd/63".into()),
                    raw: "<(...)".into(),
                    template: "/dev/fd/63".into(),
                    dq_only: true,
                    ..Default::default()
                });
                Ok(())
            }
            CommandPrefixOrSuffixItem::IoRedirect(r) => {
                p.redirs.push(r);
                self.redirect(r)
            }
        }
    }

    fn simple(&mut self, s: &SimpleCommand) -> Verdict {
        let mut parts = Parts::default();
        let persist = s.word_or_name.is_none();
        for it in s.prefix.iter().flat_map(|p| p.0.iter()) {
            self.prefix_item(it, persist, &mut parts.redirs)?;
        }
        let Some(nr) = &s.word_or_name else {
            return Ok(());
        };
        let mut words = self.expand(&nr.value)?;
        if let Some(g) = glued_close(s) {
            words.splice(0..0, self.expand(&g)?);
        }
        let mut name = self.arg_of(&words.remove(0))?;
        let decl = name.value.as_deref().is_some_and(|n| DECLARE.contains(&n));
        for w in words {
            parts.args.push(self.arg_of(&w)?);
        }
        for it in s.suffix.iter().flat_map(|x| x.0.iter()) {
            self.suffix_item(it, decl, &mut parts)?;
        }
        self.run(&mut name, parts, decl)
    }

    /// 語の集まりが揃った単純コマンドを判定へ渡す
    fn run(&mut self, name: &mut Arg, mut parts: Parts, decl: bool) -> Verdict {
        let stdin =
            last_stdin(&parts.redirs, &self.st.vars).unwrap_or_else(|| self.st.stdin.clone());
        for (idx, is_write, sc) in std::mem::take(&mut parts.psubs) {
            parts.args[idx].psub = self.psub_walk(is_write, sc, &stdin)?;
        }
        if self.st.timed && name.value.as_deref().is_some_and(|n| n.starts_with('-')) {
            parts
                .args
                .insert(0, std::mem::replace(name, Arg::literal("time")));
        }
        let base = name.value.clone().unwrap_or_default();
        if base == "read" {
            let vars: Vec<String> = parts
                .args
                .iter()
                .filter_map(|a| a.value.clone())
                .filter(|t| !t.starts_with('-'))
                .collect();
            vars.iter().for_each(|v| self.taint(v));
        }
        // 代入構文以外で `COMSPEC` を書き換えうる組み込み（C8）
        check_comspec_builtin(self.cx, &base, &parts.args)?;
        if decl {
            return Ok(());
        }
        self.st.out = stdout_of(&basename(&base), &parts.args, &stdin);
        check_command(self.cx, name, &parts.args, &stdin, self.depth)
    }
}
