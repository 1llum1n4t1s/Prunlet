//! PowerShell 本文の判定。常駐解析器（analyzer.ps1）が返す事象（コマンド・メソッド呼び出し）を、共通の判定表（command.rs）へ渡す。
//! 規則: S1 構文エラー、S2 削除語、S3 iex、S4 動的な名前、S5 危険なメソッド、S7 Start-Process、S8 既定値の注入、
//! S9 静的な末尾、S11 解析器不在、W4 動的値が単引用の文字列定数の中だけなら許可、
//! E1 本人が HKLM に登録した実行ファイルだけの昇格起動（S7 の拒否だけを外す）。
mod admin;
mod client;
mod guard;
mod peer;
#[cfg(test)]
mod tests;

pub use client::{Client, PsStats};
#[cfg(test)]
pub use client::{Trace, cold_lock};

use super::command::check_command;
use super::model::{
    Arg, Ctx, Interp, MAX_DEPTH, MAX_NESTING, PsAnalyzer, PsRequest, Reason, SENT, Stdin, Verdict,
    cat,
};
use serde_json::Value;

/// W4 で動的な値の代わりに本文へ置く名前（`wrap.rs` と同じ）
const W4_NAME: &str = "QQDYNQQ";

/// 常駐の解析器を使う `PsAnalyzer`。`cli`・`config` は管理者起動の固定形の照合に、`allow` は本人が登録した昇格起動の許可リスト（規則 E1）に使う。
pub struct Analyzer {
    client: Client,
    cli: String,
    config: String,
    allow: Vec<String>,
}

impl Analyzer {
    pub fn new(client: Client, cli: &str, config: &str, allow: &[String]) -> Analyzer {
        Analyzer {
            client,
            cli: cli.into(),
            config: config.into(),
            allow: allow.to_vec(),
        }
    }
}

fn reject(category: &'static str, rule: &'static str, token: impl Into<String>) -> Verdict {
    Err(Reason {
        category,
        rule,
        token: token.into(),
        interp: Interp::PowerShell,
        node: String::new(),
    })
}

/// 括弧の入れ子の最大値（引用符を考えず、過大に見積もる）。解析器のスタック溢れを避けるため、送る前に数える。
fn bracket_peak(code: &str) -> usize {
    let (mut cur, mut max) = (0i64, 0i64);
    for c in code.chars() {
        cur = match c {
            '(' | '{' | '[' => cur + 1,
            ')' | '}' | ']' => (cur - 1).max(0),
            _ => cur,
        };
        max = max.max(cur);
    }
    max as usize
}

/// 解析器へ送る前に決まる拒否
fn precheck(req: &PsRequest, depth: u32) -> Verdict {
    if depth > MAX_DEPTH || bracket_peak(req.code) > MAX_NESTING {
        return reject(cat::DEPTH, "P9", "PowerShell nesting");
    }
    if req.code.contains(SENT) {
        return reject(cat::SYNTAX, "S1", "reserved character U+E000");
    }
    Ok(())
}

impl PsAnalyzer for Analyzer {
    fn analyze(&mut self, req: &PsRequest, depth: u32) -> Verdict {
        precheck(req, depth)?;
        let reply = self
            .client
            .request(req.code, req.sentinel)
            .and_then(|r| serde_json::from_str::<Value>(&r).ok());
        let Some(reply) = reply else {
            return reject(
                cat::PS_UNAVAILABLE,
                "S11",
                "PowerShell analyzer unavailable",
            );
        };
        let (cli, config) = (self.cli.clone(), self.config.clone());
        // 入れ子の pwsh が `-NoProfile` でなければ、プロファイルで引数を足されうるので E1 を使わない
        let allow = if req.elevation {
            self.allow.clone()
        } else {
            Vec::new()
        };
        let trust = Trust {
            config: &config,
            allow: &allow,
        };
        let mut cx = Ctx::new(&cli, self, Interp::PowerShell);
        judge_reply(&mut cx, &reply, req, &trust, depth)
    }
}

/// 管理者起動の判定に使う、配置済みの設定と登録済みの許可リスト
struct Trust<'a> {
    config: &'a str,
    allow: &'a [String],
}

/// 解析器の応答（構文エラー・事象の列）を判定する。構文エラーはどの系統でも拒否する（S1）
fn judge_reply(cx: &mut Ctx, reply: &Value, req: &PsRequest, trust: &Trust, depth: u32) -> Verdict {
    if reply["err"] == 1 {
        return cx.deny(cat::SYNTAX, "S1", req.code);
    }
    let Some(events) = reply["ev"].as_array().filter(|_| reply["ok"] == 1) else {
        return cx.deny(
            cat::PS_UNAVAILABLE,
            "S11",
            "PowerShell analyzer unavailable",
        );
    };
    if req.sentinel && reply["sent"] != true {
        return cx.deny(
            cat::DYN_BODY,
            "W4",
            "dynamic value outside a single-quoted string",
        );
    }
    events
        .iter()
        .try_for_each(|ev| judge_event(cx, ev, req.sentinel, trust, depth))
}

fn judge_event(cx: &mut Ctx, ev: &Value, sentinel: bool, trust: &Trust, depth: u32) -> Verdict {
    match ev["k"].as_str() {
        Some("c") => judge_command(cx, ev, sentinel, trust, depth),
        Some("m") => cx.deny(cat::PS_METHOD, "S5", ev["name"].as_str().unwrap_or("")),
        Some("d") => cx.deny(cat::PS_DEFAULTS, "S8", "$PSDefaultParameterValues"),
        _ => cx.deny(cat::PS_UNAVAILABLE, "S11", "unknown analyzer event"),
    }
}

fn judge_command(cx: &mut Ctx, ev: &Value, sentinel: bool, trust: &Trust, depth: u32) -> Verdict {
    if admin::is_admin_start(ev, cx.cli, trust.config) {
        return Ok(());
    }
    // 登録済みの実行ファイルの昇格起動（E1）は S7 の拒否だけを外し、下の他の規則は通す
    if admin::is_elevated_start(ev) && !admin::is_allowed_elevation(ev, cx.cli, trust.allow) {
        return cx.deny(cat::PS_ELEVATE, "S7", "Start-Process -Verb");
    }
    let mut name = to_arg(&ev["n"], sentinel);
    name.glob = ev["n"]["gl"] == 1;
    let args: Vec<Arg> = ev["a"]
        .as_array()
        .map(|a| a.iter().map(|v| to_arg(v, sentinel)).collect())
        .unwrap_or_default();
    guard::check(cx, &name, &args)?;
    check_command(cx, &name, &args, &stdin_of(ev), depth)
}

/// パイプの前段が静的な文字列ならその本文、前段があって静的でなければ動的、先頭なら入力なし
fn stdin_of(ev: &Value) -> Stdin {
    match (ev["pi"].as_u64().unwrap_or(0), ev["so"].as_str()) {
        (0, _) => Stdin::None,
        (_, Some(text)) => Stdin::Static(text.into()),
        _ => Stdin::Dyn,
    }
}

/// 事象の語を判定表の語にする。W4 の番兵を含む値は、静的ではなく動的な値として扱う
fn to_arg(v: &Value, sentinel: bool) -> Arg {
    let text = v["t"].as_str().unwrap_or("");
    let is_static = v["s"] == 1 && !(sentinel && text.contains(W4_NAME));
    let why = (!is_static).then(|| v["w"].as_str().unwrap_or("W4").to_string());
    Arg {
        value: is_static.then(|| text.to_string()),
        raw: v["r"].as_str().unwrap_or("").into(),
        why,
        is_parameter: v["p"] == 1,
        template: if is_static {
            text.into()
        } else {
            text.replace(W4_NAME, &SENT.to_string())
        },
        dq_only: true,
        group: v["g"].as_u64().unwrap_or(0) as u32,
        ..Default::default()
    }
}
