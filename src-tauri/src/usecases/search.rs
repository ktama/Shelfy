//! 検索（doc/SPECIFICATION.md 第 5 節）

use std::cmp::Reverse;
use std::collections::HashMap;

use crate::domain::{Item, ItemId, ItemType, ShelfId};
use crate::ports::{ItemRepository, ShelfRepository};
use crate::text::{fold, fold_width};
use crate::usecases::items::{group_by_shelf, with_shelf_names, ItemWithShelf};

/// 検索文字列を解析した結果
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchQuery {
    /// プレフィックスを持たないトークン。すべてを満たすものを探す。
    pub terms: Vec<String>,
    /// `box:` Shelf 名の部分一致
    pub shelf_filter: Option<String>,
    /// `type:` 種別の完全一致
    pub type_filter: Option<String>,
    /// `in:` Shelf 名の完全一致
    pub in_shelf_filter: Option<String>,
}

impl SearchQuery {
    /// 条件が 1 つも指定されていない
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
            && self.shelf_filter.is_none()
            && self.type_filter.is_none()
            && self.in_shelf_filter.is_none()
    }

    /// 空白で区切ったトークン列として解析する。
    /// 同じプレフィックスが複数あれば最後の指定が有効になる。
    /// プレフィックスの後ろが空のトークンは無視する。
    /// プレフィックスが全角で入力されても読めるよう、先に字の幅を揃える。
    pub fn parse(text: &str) -> Self {
        let mut query = SearchQuery::default();

        for token in fold_width(text).split_whitespace() {
            if let Some(value) = strip_prefix_ci(token, "box:") {
                if !value.is_empty() {
                    query.shelf_filter = Some(value.to_string());
                }
            } else if let Some(value) = strip_prefix_ci(token, "type:") {
                if !value.is_empty() {
                    query.type_filter = Some(value.to_string());
                }
            } else if let Some(value) = strip_prefix_ci(token, "in:") {
                if !value.is_empty() {
                    query.in_shelf_filter = Some(value.to_string());
                }
            } else {
                query.terms.push(token.to_string());
            }
        }

        query
    }
}

/// 大文字小文字を区別せずにプレフィックスを剥がす。
/// 先頭が多バイト文字のときに文字の途中で切らないよう、`get` で境界を確かめる。
fn strip_prefix_ci<'a>(token: &'a str, prefix: &str) -> Option<&'a str> {
    let head = token.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        Some(token[prefix.len()..].trim())
    } else {
        None
    }
}

/// 検索する。
/// すべての語が、表示名、参照先、メモ、所属 Shelf 名のいずれかに見つかれば該当とする。
/// 絞り込みは、その結果に対して全て満たす形で適用する。
pub fn search_items(
    items: &dyn ItemRepository,
    shelves: &dyn ShelfRepository,
    text: &str,
) -> Vec<ItemWithShelf> {
    let query = SearchQuery::parse(text);
    if query.is_empty() {
        return Vec::new();
    }

    let terms: Vec<String> = query.terms.iter().map(|t| fold(t)).collect();
    let shelf_filter = query.shelf_filter.as_deref().map(fold);
    let in_shelf_filter = query.in_shelf_filter.as_deref().map(fold);
    // 既知の 3 種以外は絞り込みに使わない
    let wanted_type = query.type_filter.as_deref().and_then(ItemType::from_filter);
    let shelf_names: HashMap<ShelfId, String> = shelves
        .all()
        .iter()
        .map(|s| (s.id(), fold(s.name())))
        .collect();

    let mut ranks: HashMap<ItemId, u32> = HashMap::new();
    let mut found = items.all();
    found.retain(|item| {
        let shelf_name = shelf_names.get(&item.shelf_id()).map_or("", String::as_str);
        if wanted_type.is_some_and(|t| item.item_type() != t)
            || shelf_filter
                .as_ref()
                .is_some_and(|f| !shelf_name.contains(f))
            || in_shelf_filter.as_ref().is_some_and(|f| shelf_name != f)
        {
            return false;
        }
        match rank_of(item, shelf_name, &terms) {
            Some(rank) => {
                ranks.insert(item.id(), rank);
                true
            }
            None => false,
        }
    });

    let mut found = group_by_shelf(with_shelf_names(shelves, found));
    // 語が無ければ一致の良さに差がない。棚ごとにまとめたまま返す。
    if !terms.is_empty() {
        // 安定な並べ替えなので、同点のものは棚ごとの順を保つ
        found.sort_by_key(|r| (ranks[&r.item.id()], Reverse(r.item.last_accessed_at())));
    }
    found
}

/// 一致の良さ。小さいほど良い。見つからない語が 1 つでもあれば `None`。
/// 段階は doc/SPECIFICATION.md 第 7.3 節で決めている。
fn rank_of(item: &Item, shelf_name: &str, terms: &[String]) -> Option<u32> {
    let name = fold(item.display_name());
    let target = fold(item.target());
    let memo = item.memo().map(fold).unwrap_or_default();

    terms
        .iter()
        .map(|term| {
            if name.starts_with(term) {
                Some(0)
            } else if name.contains(term) {
                Some(1)
            } else if target.contains(term) || memo.contains(term) {
                Some(2)
            } else if shelf_name.contains(term) {
                Some(3)
            } else {
                None
            }
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FixedClock, InMemoryItemRepository, InMemoryShelfRepository};
    use crate::usecases::items::{add_item_with_memo, AddItemResult};
    use crate::usecases::shelves::{create_shelf, CreateShelfResult};
    use time::macros::datetime;
    use time::OffsetDateTime;

    // --- クエリの解析 ---

    #[test]
    fn parse_splits_free_text_into_terms() {
        let q = SearchQuery::parse("  報告　書類 ");
        assert_eq!(q.terms, ["報告", "書類"]);
        assert_eq!(q.shelf_filter, None);
    }

    #[test]
    fn parse_reads_the_three_prefixes() {
        let q = SearchQuery::parse("box:仕事 type:url in:ツール report");
        assert_eq!(q.shelf_filter.as_deref(), Some("仕事"));
        assert_eq!(q.type_filter.as_deref(), Some("url"));
        assert_eq!(q.in_shelf_filter.as_deref(), Some("ツール"));
        assert_eq!(q.terms, ["report"]);
    }

    #[test]
    fn parse_ignores_case_of_the_prefix_itself() {
        let q = SearchQuery::parse("BOX:仕事 Type:File IN:ツール");
        assert_eq!(q.shelf_filter.as_deref(), Some("仕事"));
        assert_eq!(q.type_filter.as_deref(), Some("File"));
        assert_eq!(q.in_shelf_filter.as_deref(), Some("ツール"));
    }

    #[test]
    fn parse_reads_prefixes_typed_in_full_width() {
        let q = SearchQuery::parse("ｔｙｐｅ：ｕｒｌ　ｂｏｘ：仕事");
        assert_eq!(q.type_filter.as_deref(), Some("url"));
        assert_eq!(q.shelf_filter.as_deref(), Some("仕事"));
        assert!(q.terms.is_empty());
    }

    #[test]
    fn parse_keeps_the_last_value_when_a_prefix_repeats() {
        let q = SearchQuery::parse("box:A box:B");
        assert_eq!(q.shelf_filter.as_deref(), Some("B"));
    }

    #[test]
    fn parse_ignores_prefixes_without_a_value() {
        let q = SearchQuery::parse("box: type: in:");
        assert_eq!(q.shelf_filter, None);
        assert_eq!(q.type_filter, None);
        assert_eq!(q.in_shelf_filter, None);
        assert!(q.terms.is_empty());
        assert!(q.is_empty());
    }

    #[test]
    fn parse_treats_unknown_prefixes_as_free_text() {
        let q = SearchQuery::parse("tag:重要");
        assert_eq!(q.terms, ["tag:重要"]);
    }

    #[test]
    fn parse_handles_tokens_shorter_than_a_prefix_and_multibyte_heads() {
        // 先頭が多バイト文字でも、文字の途中で切らずに扱えること
        let q = SearchQuery::parse("報 ツール 仕事");
        assert_eq!(q.terms, ["報", "ツール", "仕事"]);
        assert_eq!(q.shelf_filter, None);

        let q = SearchQuery::parse("a");
        assert_eq!(q.terms, ["a"]);
    }

    #[test]
    fn empty_query_is_reported_as_empty() {
        assert!(SearchQuery::parse("").is_empty());
        assert!(SearchQuery::parse("    ").is_empty());
        assert!(!SearchQuery::parse("a").is_empty());
        assert!(!SearchQuery::parse("type:url").is_empty());
    }

    // --- 検索の実行 ---

    struct Fixture {
        items: InMemoryItemRepository,
        shelves: InMemoryShelfRepository,
        work: ShelfId,
        tools: ShelfId,
    }

    fn fixture() -> Fixture {
        let shelves = InMemoryShelfRepository::new();
        let clock = FixedClock::new(datetime!(2026-01-05 12:00:00 UTC));
        let items = InMemoryItemRepository::new();

        let work = match create_shelf(&shelves, "仕事", None) {
            CreateShelfResult::Success { shelf } => shelf.id(),
            o => panic!("{o:?}"),
        };
        let tools = match create_shelf(&shelves, "ツール", None) {
            CreateShelfResult::Success { shelf } => shelf.id(),
            o => panic!("{o:?}"),
        };

        let add = |shelf, t, target: &str, name: &str, memo: Option<&str>| match add_item_with_memo(
            &items,
            &shelves,
            &clock,
            shelf,
            t,
            target,
            name,
            memo.map(|m| m.to_string()),
        ) {
            AddItemResult::Success { item } => item.id(),
            o => panic!("{o:?}"),
        };

        add(
            work,
            ItemType::File,
            "C:\\work\\report.xlsx",
            "月次レポート",
            Some("経理向け"),
        );
        add(work, ItemType::Folder, "C:\\work\\design", "設計資料", None);
        add(
            tools,
            ItemType::Url,
            "https://example.com/docs",
            "ドキュメント",
            None,
        );
        add(
            tools,
            ItemType::File,
            "C:\\tools\\report-viewer.exe",
            "ビューア",
            None,
        );

        Fixture {
            items,
            shelves,
            work,
            tools,
        }
    }

    fn names(found: &[ItemWithShelf]) -> Vec<String> {
        let mut n: Vec<String> = found
            .iter()
            .map(|r| r.item.display_name().to_string())
            .collect();
        n.sort();
        n
    }

    #[test]
    fn empty_query_returns_nothing() {
        let f = fixture();
        assert!(search_items(&f.items, &f.shelves, "").is_empty());
        assert!(search_items(&f.items, &f.shelves, "   ").is_empty());
    }

    #[test]
    fn free_text_matches_display_name_target_and_memo() {
        let f = fixture();

        assert_eq!(
            names(&search_items(&f.items, &f.shelves, "レポート")),
            vec!["月次レポート"]
        );
        assert_eq!(
            names(&search_items(&f.items, &f.shelves, "design")),
            vec!["設計資料"]
        );
        assert_eq!(
            names(&search_items(&f.items, &f.shelves, "経理")),
            vec!["月次レポート"]
        );
    }

    #[test]
    fn free_text_is_case_insensitive() {
        let f = fixture();
        assert_eq!(
            names(&search_items(&f.items, &f.shelves, "REPORT")).len(),
            2
        );
    }

    #[test]
    fn free_text_matching_a_shelf_name_returns_the_whole_shelf() {
        let f = fixture();
        let found = search_items(&f.items, &f.shelves, "ツール");
        assert_eq!(names(&found), vec!["ドキュメント", "ビューア"]);
    }

    #[test]
    fn shelf_name_hits_are_not_duplicated_with_direct_hits() {
        let f = fixture();
        // 「仕事」は Shelf 名にのみ一致する。所属 2 件がそれぞれ 1 度ずつ出る。
        let found = search_items(&f.items, &f.shelves, "仕事");
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn type_filter_narrows_by_kind() {
        let f = fixture();
        let found = search_items(&f.items, &f.shelves, "type:url");
        assert_eq!(names(&found), vec!["ドキュメント"]);

        let found = search_items(&f.items, &f.shelves, "type:FOLDER");
        assert_eq!(names(&found), vec!["設計資料"]);
    }

    #[test]
    fn unknown_type_filter_is_ignored_rather_than_breaking_the_search() {
        let f = fixture();
        // 不正な値の条件は使わないので、全件が対象になる
        let found = search_items(&f.items, &f.shelves, "type:shortcut");
        assert_eq!(found.len(), 4);
    }

    #[test]
    fn box_filter_matches_shelf_names_partially() {
        let f = fixture();
        let found = search_items(&f.items, &f.shelves, "box:ツー");
        assert_eq!(names(&found), vec!["ドキュメント", "ビューア"]);
    }

    #[test]
    fn in_filter_requires_an_exact_shelf_name() {
        let f = fixture();
        assert_eq!(search_items(&f.items, &f.shelves, "in:ツー").len(), 0);
        assert_eq!(search_items(&f.items, &f.shelves, "in:ツール").len(), 2);
    }

    #[test]
    fn filters_combine_with_free_text() {
        let f = fixture();
        let found = search_items(&f.items, &f.shelves, "report type:file");
        assert_eq!(names(&found), vec!["ビューア", "月次レポート"]);

        let found = search_items(&f.items, &f.shelves, "report type:file in:ツール");
        assert_eq!(names(&found), vec!["ビューア"]);
    }

    #[test]
    fn filters_alone_apply_to_every_item() {
        let f = fixture();
        let found = search_items(&f.items, &f.shelves, "box:仕事");
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|r| r.item.shelf_id() == f.work));
    }

    #[test]
    fn pattern_characters_are_matched_literally() {
        let f = fixture();
        // SQL のパターン文字が万能記号として働かないこと
        assert!(search_items(&f.items, &f.shelves, "%").is_empty());
        assert!(search_items(&f.items, &f.shelves, "_").is_empty());
    }

    #[test]
    fn results_carry_the_owning_shelf_name() {
        let f = fixture();
        let found = search_items(&f.items, &f.shelves, "ドキュメント");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].shelf_name, "ツール");
        assert_eq!(found[0].item.shelf_id(), f.tools);
    }

    /// 第 7.3 節：棚ごとにまとめ、棚の中は並び順にする。
    /// ストアの走査順は決まらないので、入れた順に頼らないことを確かめる。
    #[test]
    fn results_are_grouped_by_shelf_and_keep_the_order_within_it() {
        let f = fixture();
        let mut mixed = f.items.all();
        mixed.sort_by_key(|i| std::cmp::Reverse(i.sort_order()));
        let items = InMemoryItemRepository::with(mixed);

        let found = search_items(&items, &f.shelves, "type:unknown");

        let order: Vec<&str> = found.iter().map(|r| r.item.display_name()).collect();
        assert_eq!(
            order,
            vec!["ドキュメント", "ビューア", "月次レポート", "設計資料"]
        );
    }

    // --- 複数の語 ---

    #[test]
    fn every_term_must_match_in_any_order_and_any_place() {
        let f = fixture();
        // 表示名とメモ
        for text in ["レポート 経理", "経理 レポート", "経理　月次"] {
            assert_eq!(
                names(&search_items(&f.items, &f.shelves, text)),
                vec!["月次レポート"],
                "{text}"
            );
        }
        // Shelf 名とパス
        assert_eq!(
            names(&search_items(&f.items, &f.shelves, "ツール report")),
            vec!["ビューア"]
        );
        assert!(search_items(&f.items, &f.shelves, "レポート 見当たらない語").is_empty());
    }

    #[test]
    fn full_and_half_width_are_treated_as_the_same() {
        let f = fixture();
        for text in ["ﾚﾎﾟｰﾄ", "ＤＯＣＳ type:url", "in:ﾂｰﾙ ﾄﾞｷｭﾒﾝﾄ", "box:ﾂｰ docs"]
        {
            assert_eq!(search_items(&f.items, &f.shelves, text).len(), 1, "{text}");
        }
    }

    // --- 並び順 ---

    /// 表示名、参照先、メモを指定した Item だけの置き場を作り、検索結果の表示名を返す
    fn ranked(
        entries: &[(&str, &str, Option<OffsetDateTime>)],
        shelf_name: &str,
        text: &str,
    ) -> Vec<String> {
        let shelves = InMemoryShelfRepository::new();
        let shelf = match create_shelf(&shelves, shelf_name, None) {
            CreateShelfResult::Success { shelf } => shelf.id(),
            o => panic!("{o:?}"),
        };
        let items = entries
            .iter()
            .enumerate()
            .map(|(n, (name, target, accessed))| {
                Item::new(
                    ItemId::new(),
                    shelf,
                    ItemType::File,
                    *target,
                    *name,
                    datetime!(2026-01-05 12:00:00 UTC),
                    None,
                    n as i32,
                    *accessed,
                )
                .unwrap()
            })
            .collect();
        search_items(&InMemoryItemRepository::with(items), &shelves, text)
            .iter()
            .map(|r| r.item.display_name().to_string())
            .collect()
    }

    #[test]
    fn better_matches_come_first() {
        let order = ranked(
            &[
                ("棚だけ", r"C:\1", None),
                ("パス", r"C:\plan.txt", None),
                ("my plan", r"C:\2", None),
                ("Plan B", r"C:\3", None),
            ],
            "plans",
            "plan",
        );
        assert_eq!(order, ["Plan B", "my plan", "パス", "棚だけ"]);
    }

    #[test]
    fn equally_good_matches_put_the_latest_used_first() {
        let order = ranked(
            &[
                ("plan 未使用", r"C:\1", None),
                ("plan 古い", r"C:\2", Some(datetime!(2026-02-01 0:00 UTC))),
                ("plan 新しい", r"C:\3", Some(datetime!(2026-03-01 0:00 UTC))),
                // 使ったばかりでも、一致の良さは越えない
                ("my plan", r"C:\4", Some(datetime!(2026-04-01 0:00 UTC))),
            ],
            "棚",
            "plan",
        );
        assert_eq!(
            order,
            ["plan 新しい", "plan 古い", "plan 未使用", "my plan"]
        );
    }

    /// 1 つの語が弱くしか当たらなくても、ほかの語の良し悪しは順序に効く。
    #[test]
    fn every_term_counts_toward_the_order() {
        let order = ranked(
            &[("月次 報告", r"C:\1", None), ("報告 月末", r"C:\2", None)],
            "仕事",
            "仕事 報告",
        );
        assert_eq!(order, ["報告 月末", "月次 報告"]);
    }
}
