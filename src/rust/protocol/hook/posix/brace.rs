//! ブレース展開（コンマ形だけ）。`{rm,x}` のように展開で名前が作られる語を、展開後の語として判定へ渡す。
/// 展開の結果として返す語数の上限
const BRACE_MAX: usize = 64;

/// 展開の対象になる文字（引用符・退避の外で、`$(…)`・`${…}` の外にあるもの）を判定する走査の状態
#[derive(Default)]
struct Scan {
    single: bool,
    double: bool,
    escaped: bool,
    /// 直前が `$` か
    dollar: bool,
    /// `$(…)`・`${…}` の中の入れ子の深さ
    group: i32,
}

impl Scan {
    fn live(&mut self, c: char) -> bool {
        if std::mem::take(&mut self.escaped) {
            return false;
        }
        if self.group > 0 {
            self.group += group_delta(c);
            return false;
        }
        let after_dollar = std::mem::take(&mut self.dollar);
        match c {
            '\\' if !self.single => self.escaped = true,
            '\'' if !self.double => self.single = !self.single,
            '"' if !self.single => self.double = !self.double,
            '(' | '{' if after_dollar && !self.single => self.group = 1,
            '$' => self.dollar = !self.single,
            _ => return !self.single && !self.double,
        }
        false
    }
}

fn group_delta(c: char) -> i32 {
    match c {
        '(' | '{' => 1,
        ')' | '}' => -1,
        _ => 0,
    }
}

struct Brace {
    open: usize,
    close: usize,
    /// 各候補の範囲（文字位置）
    alts: Vec<(usize, usize)>,
}

fn find_brace(ch: &[char], live: &[bool]) -> Option<Brace> {
    (0..ch.len())
        .filter(|&i| live[i] && ch[i] == '{')
        .find_map(|i| brace_at(ch, live, i))
}

/// 位置 open の `{` から対応する `}` までのコンマ区切りの候補。候補が2つ未満なら展開ではない。
fn brace_at(ch: &[char], live: &[bool], open: usize) -> Option<Brace> {
    let (mut depth, mut start, mut alts) = (0, open + 1, vec![]);
    for i in (open..ch.len()).filter(|&i| live[i]) {
        depth += i32::from(ch[i] == '{') - i32::from(ch[i] == '}');
        if ch[i] == ',' && depth == 1 {
            alts.push((start, i));
            start = i + 1;
        }
        if depth == 0 {
            alts.push((start, i));
            return (alts.len() > 1).then_some(Brace {
                open,
                close: i,
                alts,
            });
        }
    }
    None
}

/// 語を展開する。結果は構文を保った生の語のまま返す。
/// 語数が BRACE_MAX を超えるときは、残りを検査できないため None を返す（呼び出し側は拒否する）。
pub fn expand_braces(raw: &str) -> Option<Vec<String>> {
    let mut out = vec![];
    expand_into(raw, &mut out).then_some(out)
}

/// 展開結果を out へ足す。上限を超えたら false
fn expand_into(raw: &str, out: &mut Vec<String>) -> bool {
    let ch: Vec<char> = raw.chars().collect();
    let mut scan = Scan::default();
    let live: Vec<bool> = ch.iter().map(|&c| scan.live(c)).collect();
    let Some(b) = find_brace(&ch, &live) else {
        out.push(raw.to_string());
        return out.len() <= BRACE_MAX;
    };
    let pre: String = ch[..b.open].iter().collect();
    let post: String = ch[b.close + 1..].iter().collect();
    b.alts.iter().all(|&(a, z)| {
        let mid: String = ch[a..z].iter().collect();
        expand_into(&format!("{pre}{mid}{post}"), out)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comma_forms_expand() {
        assert_eq!(expand_braces("{r,x}m").unwrap(), vec!["rm", "xm"]);
        assert_eq!(
            expand_braces("a{b,c{d,e}}").unwrap(),
            vec!["ab", "acd", "ace"]
        );
    }

    #[test]
    fn quoted_or_single_alternative_braces_do_not_expand() {
        assert_eq!(expand_braces("'{a,b}'").unwrap(), vec!["'{a,b}'"]);
        assert_eq!(expand_braces("{a}").unwrap(), vec!["{a}"]);
        assert_eq!(expand_braces("${x}").unwrap(), vec!["${x}"]);
        assert_eq!(
            expand_braces("$(echo {a,b})").unwrap(),
            vec!["$(echo {a,b})"]
        );
    }

    #[test]
    fn expansion_over_the_cap_is_refused() {
        assert!(expand_braces(&"{a,b}".repeat(6)).is_some());
        assert!(expand_braces(&"{a,b}".repeat(7)).is_none());
    }
}
