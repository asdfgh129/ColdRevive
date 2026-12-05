//! 日志脱敏（R-14 的日志侧）。
//!
//! 判据（DOC-41 S-8 第三条）：抽样 200 行日志**不得**出现绝对路径与样本文件名。
//! 理由很直接：共享目录之外的文件不得被发布，日志里泄露同样的信息也是泄露——
//! 一份 `[A] FR-01 入库: C:\Users\alice\Desktop\报税表.xlsx` 已经把文件名交出去了。
//!
//! 两个工具：
//! - `PATH`：绝对路径统一替换成这个占位串。日志里保留「有个路径」这件事，丢掉路径本身。
//! - `tag(name)`：文件名替换成 `<file:xxxxxxxx>`，取 sha256 前 8 位。
//!   保留可区分性（不同文件前缀不同，排查时还能对上号），但不可逆推原名。
//!
//! 刻意**不**做通用正则替换：那种「看起来都脱敏了」的实现很难审计。
//! 这里只在明确打印路径/文件名的地方替换，点位少、可逐条核对。

pub const PATH: &str = "<path>";

/// 文件名的可区分占位：`<file:3f2a9c1b>`。
pub fn tag(name: &str) -> String {
    let h = cr_hash::sha256_hex(name.as_bytes());
    format!("<file:{}>", &h[..8])
}

/// 目录路径的占位（目录名同样是用户内容，不能只挡文件名）。
pub const DIR: &str = "<dir>";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_is_stable_distinct_and_irreversible() {
        let a = tag("报税表.xlsx");
        assert_eq!(a, tag("报税表.xlsx"), "同一名字必须稳定");
        assert_ne!(a, tag("报税表(1).xlsx"), "不同名字必须可区分");
        assert!(a.starts_with("<file:") && a.len() == 15, "{a}");
        assert!(!a.contains("报税"), "不得回显原名");
        assert!(!a.contains('\\') && !a.contains('/'), "不得含路径分隔符");
    }
}
