//! Trade 生命周期状态机（NEX-003 Pass 1A）。
//!
//! 本模块**纯逻辑、无 IO**，仅负责：
//! 1. 解析交易所返回的成交状态字符串（仅接受 `MATCHED` / `CONFIRMED` / `FAILED`）；
//! 2. 按 token 维护有界 FIFO 的 `trade_id -> TradeStatus` 状态表；
//! 3. 对每次观察给出分类结果（首次 / 正常跃迁 / 幂等重复 / 迟到忽略），
//!    矛盾跃迁与无效状态一律 fail-closed 返回错误且不修改已保存状态。
//!
//! ## 状态口径（用户确认）
//!
//! - 合法状态仅 [`TradeStatus::Matched`]、[`TradeStatus::Confirmed`]、[`TradeStatus::Failed`]；
//!   空 / `MINED` / 小写 / 其他未知字符串 → [`TradeLifecycleError::InvalidStatus`]（绝不当作 MATCHED）。
//! - 允许：
//!   - 首次直接见 `MATCHED` / `CONFIRMED` / `FAILED`（均放行，由上层 service 决定后续 warn/撤单）；
//!   - `MATCHED → CONFIRMED`、`MATCHED → FAILED`；
//!   - 同态重复 → 幂等丢弃（不改变状态）；
//!   - `CONFIRMED` 后迟到 `MATCHED` → 幂等丢弃（状态保持 `CONFIRMED`，调用方记 warn）。
//! - 矛盾跃迁（`CONFIRMED → FAILED`、`FAILED → CONFIRMED`、`FAILED → MATCHED`）→
//!   [`TradeLifecycleError::Conflict`]。
//! - 本阶段**不引入** `MINED` 状态。
//!
//! 本模块不接入 service / state_sync / WAL / ledger / risk_engine / migration。

use std::collections::{HashMap, VecDeque};
use std::fmt;

/// 每个 token 有界保存的已知 trade 状态数上限（与既有去重容量一致，FIFO 淘汰最老项）。
pub const MAX_KNOWN_TRADE_IDS_PER_TOKEN: usize = 4096;

/// Trade 生命周期状态（仅三态，不引入 `MINED`）。
///
/// Serde 序列化固定为交易所口径的大写三态字符串（`MATCHED` / `CONFIRMED` / `FAILED`），
/// 供生命周期 WAL 的 payload 稳定编码；未知字符串反序列化失败（fail-closed）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum TradeStatus {
    /// 已撮合，尚未确认。
    #[serde(rename = "MATCHED")]
    Matched,
    /// 已确认（终端成功态）。
    #[serde(rename = "CONFIRMED")]
    Confirmed,
    /// 已失败（终端失败态）。
    #[serde(rename = "FAILED")]
    Failed,
}

impl TradeStatus {
    /// 规范字符串（与交易所/API 口径一致的大写形式）。
    pub fn as_str(self) -> &'static str {
        match self {
            TradeStatus::Matched => "MATCHED",
            TradeStatus::Confirmed => "CONFIRMED",
            TradeStatus::Failed => "FAILED",
        }
    }
}

impl fmt::Display for TradeStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 解析成交状态字符串。
///
/// 先 `trim()`，再**精确**匹配 `MATCHED` / `CONFIRMED` / `FAILED`（区分大小写）。
/// 空串、`MINED`、小写形式及其他未知字符串均返回 [`TradeLifecycleError::InvalidStatus`]，
/// 由调用方 fail-closed，绝不默认成 `MATCHED`。
pub fn parse_trade_status(raw: &str) -> Result<TradeStatus, TradeLifecycleError> {
    match raw.trim() {
        "MATCHED" => Ok(TradeStatus::Matched),
        "CONFIRMED" => Ok(TradeStatus::Confirmed),
        "FAILED" => Ok(TradeStatus::Failed),
        _ => Err(TradeLifecycleError::InvalidStatus(raw.to_string())),
    }
}

/// Trade 生命周期错误（fail-closed；任何分支都不得 panic）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TradeLifecycleError {
    /// 状态字符串非法（空、`MINED`、小写、未知等）。
    InvalidStatus(String),
    /// 状态跃迁矛盾（如 `CONFIRMED → FAILED`、`FAILED → CONFIRMED`、`FAILED → MATCHED`）。
    Conflict {
        trade_id: String,
        current: TradeStatus,
        incoming: TradeStatus,
    },
    /// `trade_id` 为空或仅空白（状态表不允许以空键登记）。
    EmptyTradeId,
}

impl fmt::Display for TradeLifecycleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TradeLifecycleError::InvalidStatus(raw) => write!(
                f,
                "invalid trade status {:?}: expected MATCHED, CONFIRMED, or FAILED",
                raw
            ),
            TradeLifecycleError::Conflict {
                trade_id,
                current,
                incoming,
            } => write!(
                f,
                "trade lifecycle conflict for trade_id {:?}: {} -> {} is not allowed",
                trade_id, current, incoming
            ),
            TradeLifecycleError::EmptyTradeId => write!(f, "empty trade_id"),
        }
    }
}

impl std::error::Error for TradeLifecycleError {}

/// 单次状态观察的分类结果。
///
/// `should_emit()` 为 `true` 的变体表示应向上层产出成交事件；其余为幂等忽略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TradeObservation {
    /// 首次见到该 trade，状态 `MATCHED`（应 emit）。
    FirstMatched,
    /// 首次见到该 trade，状态直接为 `CONFIRMED`（应 emit；上层按 confirmed 入账 + warn）。
    FirstConfirmed,
    /// 首次见到该 trade，状态直接为 `FAILED`（应 emit；上层有活动本单则撤单，否则 noop + warn）。
    FirstFailed,
    /// 正常跃迁 `MATCHED → CONFIRMED`（应 emit）。
    Confirmed,
    /// 正常跃迁 `MATCHED → FAILED`（应 emit）。
    Failed,
    /// 同态重复（幂等丢弃，不改变状态、不 emit）；携带当前状态。
    Duplicate(TradeStatus),
    /// `CONFIRMED` 后迟到的 `MATCHED`（幂等丢弃，状态保持 `CONFIRMED`、不 emit，调用方记 warn）。
    LateMatchedIgnored,
}

impl TradeObservation {
    /// 是否应产出成交事件：首次三态 / 正常 `Confirmed` / 正常 `Failed` 为 `true`；
    /// `Duplicate` 与 `LateMatchedIgnored` 为 `false`。
    pub fn should_emit(&self) -> bool {
        matches!(
            self,
            TradeObservation::FirstMatched
                | TradeObservation::FirstConfirmed
                | TradeObservation::FirstFailed
                | TradeObservation::Confirmed
                | TradeObservation::Failed
        )
    }

    /// 本次观察对应的（观察后的）trade 状态。
    ///
    /// - `Duplicate(status)` 返回该重复状态；
    /// - `LateMatchedIgnored` 返回 `Confirmed`（状态未回退）。
    pub fn status(&self) -> TradeStatus {
        match self {
            TradeObservation::FirstMatched => TradeStatus::Matched,
            TradeObservation::FirstConfirmed
            | TradeObservation::Confirmed
            | TradeObservation::LateMatchedIgnored => TradeStatus::Confirmed,
            TradeObservation::FirstFailed | TradeObservation::Failed => TradeStatus::Failed,
            TradeObservation::Duplicate(status) => *status,
        }
    }

    /// 是否为该 trade 的首次观察（`FirstMatched` / `FirstConfirmed` / `FirstFailed`）。
    pub fn is_first_seen(&self) -> bool {
        matches!(
            self,
            TradeObservation::FirstMatched
                | TradeObservation::FirstConfirmed
                | TradeObservation::FirstFailed
        )
    }

    /// 是否为 `CONFIRMED` 后迟到、被幂等忽略的 `MATCHED`。
    pub fn is_late_matched_ignored(&self) -> bool {
        matches!(self, TradeObservation::LateMatchedIgnored)
    }

    /// 是否为同态重复。
    pub fn is_duplicate(&self) -> bool {
        matches!(self, TradeObservation::Duplicate(_))
    }
}

/// 每个 token 一份的有界 FIFO `trade_id -> TradeStatus` 状态表。
///
/// - 容量固定为 [`MAX_KNOWN_TRADE_IDS_PER_TOKEN`]，满时淘汰最早加入的 `trade_id`；
/// - 已有 `trade_id` 的状态升级（如 `MATCHED → CONFIRMED`）原地更新，**不重复入队**，
///   不刷新其 FIFO 位置；
/// - 观察出错（无效 / 冲突 / 空 id）时**不修改**任何已有状态；
/// - `Duplicate` / `LateMatchedIgnored` 同样不修改状态。
///
/// 空 `trade_id` 约定：本表以 trim 后的非空字符串为键，空/纯空白 id 会被
/// [`Self::observe`] 以 [`TradeLifecycleError::EmptyTradeId`] 拒绝（fail-closed）。
/// 调用方（`market_events::poll_trades`）保留既有「空 id 直接 warn 并跳过」逻辑，
/// 因此不会触发该错误。
#[derive(Debug, Default, Clone)]
pub struct BoundedTradeStateMap {
    /// 插入顺序（FIFO）；仅在首次登记新 `trade_id` 时入队。
    order: VecDeque<String>,
    /// `trade_id -> 当前状态`；键与 `order` 中元素一一对应（长度恒相等）。
    states: HashMap<String, TradeStatus>,
}

impl BoundedTradeStateMap {
    /// 创建空状态表。
    pub fn new() -> Self {
        Self::default()
    }

    /// 观察一条 `(trade_id, status)`，返回分类结果；出错时不修改状态表。
    ///
    /// `trade_id` 会先 `trim()` 作为键；空/纯空白返回 [`TradeLifecycleError::EmptyTradeId`]。
    /// 冲突返回 [`TradeLifecycleError::Conflict`] 且状态保持原值。
    #[must_use = "observe 返回观察分类或 fail-closed 错误，调用方必须处理"]
    pub fn observe(
        &mut self,
        trade_id: &str,
        status: TradeStatus,
    ) -> Result<TradeObservation, TradeLifecycleError> {
        let trade_id = trade_id.trim();
        if trade_id.is_empty() {
            return Err(TradeLifecycleError::EmptyTradeId);
        }

        let Some(&current) = self.states.get(trade_id) else {
            self.insert_new(trade_id.to_string(), status);
            return Ok(match status {
                TradeStatus::Matched => TradeObservation::FirstMatched,
                TradeStatus::Confirmed => TradeObservation::FirstConfirmed,
                TradeStatus::Failed => TradeObservation::FirstFailed,
            });
        };

        let observation = match (current, status) {
            (TradeStatus::Matched, TradeStatus::Matched) => {
                TradeObservation::Duplicate(TradeStatus::Matched)
            }
            (TradeStatus::Matched, TradeStatus::Confirmed) => {
                self.states.insert(trade_id.to_string(), TradeStatus::Confirmed);
                TradeObservation::Confirmed
            }
            (TradeStatus::Matched, TradeStatus::Failed) => {
                self.states.insert(trade_id.to_string(), TradeStatus::Failed);
                TradeObservation::Failed
            }
            (TradeStatus::Confirmed, TradeStatus::Confirmed) => {
                TradeObservation::Duplicate(TradeStatus::Confirmed)
            }
            (TradeStatus::Confirmed, TradeStatus::Matched) => TradeObservation::LateMatchedIgnored,
            (TradeStatus::Confirmed, TradeStatus::Failed) => {
                return Err(TradeLifecycleError::Conflict {
                    trade_id: trade_id.to_string(),
                    current,
                    incoming: status,
                });
            }
            (TradeStatus::Failed, TradeStatus::Failed) => {
                TradeObservation::Duplicate(TradeStatus::Failed)
            }
            (TradeStatus::Failed, TradeStatus::Matched)
            | (TradeStatus::Failed, TradeStatus::Confirmed) => {
                return Err(TradeLifecycleError::Conflict {
                    trade_id: trade_id.to_string(),
                    current,
                    incoming: status,
                });
            }
        };
        Ok(observation)
    }

    /// 首次登记新 `trade_id`：必要时按 FIFO 淘汰最老项后入队。
    fn insert_new(&mut self, trade_id: String, status: TradeStatus) {
        while self.states.len() >= MAX_KNOWN_TRADE_IDS_PER_TOKEN {
            match self.order.pop_front() {
                Some(oldest) => {
                    self.states.remove(&oldest);
                }
                // 不变量 len(order) == len(states)；为空时无可淘汰项，直接退出避免死循环。
                None => break,
            }
        }
        self.order.push_back(trade_id.clone());
        self.states.insert(trade_id, status);
    }

    /// 查询某 `trade_id` 的当前状态（键按 trim 后口径）。
    pub fn get(&self, trade_id: &str) -> Option<TradeStatus> {
        self.states.get(trade_id.trim()).copied()
    }

    /// 是否已记录某 `trade_id`。
    pub fn contains(&self, trade_id: &str) -> bool {
        self.states.contains_key(trade_id.trim())
    }

    /// 当前记录的 `trade_id` 数量。
    pub fn len(&self) -> usize {
        self.states.len()
    }

    /// 状态表是否为空。
    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_accepts_exact_three_states() {
        assert_eq!(parse_trade_status("MATCHED").unwrap(), TradeStatus::Matched);
        assert_eq!(
            parse_trade_status("CONFIRMED").unwrap(),
            TradeStatus::Confirmed
        );
        assert_eq!(parse_trade_status("FAILED").unwrap(), TradeStatus::Failed);
        // trim 后精确匹配
        assert_eq!(
            parse_trade_status("  MATCHED \n").unwrap(),
            TradeStatus::Matched
        );
        assert_eq!(
            parse_trade_status("\tCONFIRMED\r").unwrap(),
            TradeStatus::Confirmed
        );
        assert_eq!(parse_trade_status(" FAILED ").unwrap(), TradeStatus::Failed);
    }

    #[test]
    fn test_parse_rejects_empty_mined_lowercase_unknown() {
        for raw in [
            "", "   ", "\t\n", "MINED", "matched", "Confirmed", "failed", "PENDING", "FILLED",
            "MATCHEDX", "MATCH", "123",
        ] {
            let err = parse_trade_status(raw).expect_err(&format!("应拒绝 {raw:?}"));
            assert_eq!(
                err,
                TradeLifecycleError::InvalidStatus(raw.to_string()),
                "错误应保留原始输入 {raw:?}"
            );
            // Display 明确包含 invalid trade status 与原始输入
            let msg = err.to_string();
            assert!(msg.contains("invalid trade status"), "msg={msg}");
            assert!(msg.contains("MATCHED"), "msg={msg}");
        }
    }

    #[test]
    fn test_first_observations_classified_and_emit() {
        let mut map = BoundedTradeStateMap::new();
        assert!(map.is_empty());
        assert_eq!(map.len(), 0);

        let obs = map.observe("tr-m", TradeStatus::Matched).unwrap();
        assert_eq!(obs, TradeObservation::FirstMatched);
        assert!(obs.is_first_seen());
        assert!(obs.should_emit());
        assert!(!obs.is_late_matched_ignored());
        assert!(!obs.is_duplicate());
        assert_eq!(obs.status(), TradeStatus::Matched);

        let obs = map.observe("tr-c", TradeStatus::Confirmed).unwrap();
        assert_eq!(obs, TradeObservation::FirstConfirmed);
        assert!(obs.is_first_seen());
        assert!(obs.should_emit());
        assert_eq!(obs.status(), TradeStatus::Confirmed);

        let obs = map.observe("tr-f", TradeStatus::Failed).unwrap();
        assert_eq!(obs, TradeObservation::FirstFailed);
        assert!(obs.is_first_seen());
        assert!(obs.should_emit());
        assert_eq!(obs.status(), TradeStatus::Failed);

        assert_eq!(map.len(), 3);
        assert!(!map.is_empty());
        assert_eq!(map.get("tr-m"), Some(TradeStatus::Matched));
        assert_eq!(map.get("tr-c"), Some(TradeStatus::Confirmed));
        assert_eq!(map.get("tr-f"), Some(TradeStatus::Failed));
        assert_eq!(map.get("missing"), None);
    }

    #[test]
    fn test_matched_to_confirmed_and_matched_to_failed() {
        let mut map = BoundedTradeStateMap::new();
        map.observe("tr-1", TradeStatus::Matched).unwrap();
        map.observe("tr-2", TradeStatus::Matched).unwrap();

        let obs = map.observe("tr-1", TradeStatus::Confirmed).unwrap();
        assert_eq!(obs, TradeObservation::Confirmed);
        assert!(!obs.is_first_seen());
        assert!(obs.should_emit());
        assert_eq!(obs.status(), TradeStatus::Confirmed);
        assert_eq!(map.get("tr-1"), Some(TradeStatus::Confirmed));

        let obs = map.observe("tr-2", TradeStatus::Failed).unwrap();
        assert_eq!(obs, TradeObservation::Failed);
        assert!(!obs.is_first_seen());
        assert!(obs.should_emit());
        assert_eq!(obs.status(), TradeStatus::Failed);
        assert_eq!(map.get("tr-2"), Some(TradeStatus::Failed));
        assert_eq!(map.len(), 2);
    }

    #[test]
    fn test_duplicate_same_state_is_idempotent_without_state_change() {
        let mut map = BoundedTradeStateMap::new();
        map.observe("tr-m", TradeStatus::Matched).unwrap();
        map.observe("tr-c", TradeStatus::Confirmed).unwrap();
        map.observe("tr-f", TradeStatus::Failed).unwrap();

        let obs = map.observe("tr-m", TradeStatus::Matched).unwrap();
        assert_eq!(obs, TradeObservation::Duplicate(TradeStatus::Matched));
        assert!(!obs.should_emit());
        assert!(!obs.is_first_seen());
        assert!(!obs.is_late_matched_ignored());
        assert!(obs.is_duplicate());
        assert_eq!(obs.status(), TradeStatus::Matched);
        assert_eq!(map.get("tr-m"), Some(TradeStatus::Matched));

        let obs = map.observe("tr-c", TradeStatus::Confirmed).unwrap();
        assert_eq!(obs, TradeObservation::Duplicate(TradeStatus::Confirmed));
        assert!(!obs.should_emit());
        assert_eq!(obs.status(), TradeStatus::Confirmed);
        assert_eq!(map.get("tr-c"), Some(TradeStatus::Confirmed));

        let obs = map.observe("tr-f", TradeStatus::Failed).unwrap();
        assert_eq!(obs, TradeObservation::Duplicate(TradeStatus::Failed));
        assert!(!obs.should_emit());
        assert_eq!(obs.status(), TradeStatus::Failed);
        assert_eq!(map.get("tr-f"), Some(TradeStatus::Failed));

        // 升级后同态重复同样幂等
        map.observe("tr-m", TradeStatus::Confirmed).unwrap();
        let obs = map.observe("tr-m", TradeStatus::Confirmed).unwrap();
        assert_eq!(obs, TradeObservation::Duplicate(TradeStatus::Confirmed));
        assert!(!obs.should_emit());
        assert_eq!(map.get("tr-m"), Some(TradeStatus::Confirmed));
        assert_eq!(map.len(), 3);
    }

    #[test]
    fn test_late_matched_after_confirmed_ignored_and_state_stays_confirmed() {
        let mut map = BoundedTradeStateMap::new();
        // 首次直接见 CONFIRMED
        let obs = map.observe("tr-late", TradeStatus::Confirmed).unwrap();
        assert_eq!(obs, TradeObservation::FirstConfirmed);
        assert!(obs.should_emit());

        let obs = map.observe("tr-late", TradeStatus::Matched).unwrap();
        assert_eq!(obs, TradeObservation::LateMatchedIgnored);
        assert!(!obs.should_emit());
        assert!(!obs.is_first_seen());
        assert!(obs.is_late_matched_ignored());
        assert!(!obs.is_duplicate());
        assert_eq!(obs.status(), TradeStatus::Confirmed);
        // 状态保持 CONFIRMED，未回退为 MATCHED
        assert_eq!(map.get("tr-late"), Some(TradeStatus::Confirmed));

        // 再迟到一次仍忽略，后续重复 CONFIRMED 仍为 Duplicate
        let obs = map.observe("tr-late", TradeStatus::Matched).unwrap();
        assert_eq!(obs, TradeObservation::LateMatchedIgnored);
        let obs = map.observe("tr-late", TradeStatus::Confirmed).unwrap();
        assert_eq!(obs, TradeObservation::Duplicate(TradeStatus::Confirmed));
        assert_eq!(map.get("tr-late"), Some(TradeStatus::Confirmed));
    }

    #[test]
    fn test_all_conflicting_transitions_error_and_leave_map_unchanged() {
        let cases = [
            ("tr-confirmed", TradeStatus::Confirmed, TradeStatus::Failed),
            ("tr-failed-c", TradeStatus::Failed, TradeStatus::Confirmed),
            ("tr-failed-m", TradeStatus::Failed, TradeStatus::Matched),
        ];
        for (trade_id, current, incoming) in cases {
            let mut map = BoundedTradeStateMap::new();
            map.observe(trade_id, current).unwrap();
            let err = map.observe(trade_id, incoming).unwrap_err();
            assert_eq!(
                err,
                TradeLifecycleError::Conflict {
                    trade_id: trade_id.to_string(),
                    current,
                    incoming,
                },
                "case {current} -> {incoming}"
            );
            let msg = err.to_string();
            assert!(msg.contains("conflict"), "msg={msg}");
            assert!(msg.contains(current.as_str()), "msg={msg}");
            assert!(msg.contains(incoming.as_str()), "msg={msg}");
            // 冲突后状态保持不变
            assert_eq!(map.get(trade_id), Some(current));
            assert_eq!(map.len(), 1);
            // 原状态重复仍是 Duplicate，证明 map 未被破坏
            let obs = map.observe(trade_id, current).unwrap();
            assert_eq!(obs, TradeObservation::Duplicate(current));
        }
    }

    #[test]
    fn test_empty_and_blank_trade_id_rejected_without_mutation() {
        let mut map = BoundedTradeStateMap::new();
        assert_eq!(
            map.observe("", TradeStatus::Matched).unwrap_err(),
            TradeLifecycleError::EmptyTradeId
        );
        assert_eq!(
            map.observe("   \t\n", TradeStatus::Confirmed).unwrap_err(),
            TradeLifecycleError::EmptyTradeId
        );
        assert!(map.is_empty());
        assert_eq!(map.len(), 0);
        assert_eq!(map.get(""), None);

        // 已有条目时，空 id 错误不得改动已有状态/容量
        map.observe("tr-1", TradeStatus::Matched).unwrap();
        assert_eq!(
            map.observe("", TradeStatus::Failed).unwrap_err(),
            TradeLifecycleError::EmptyTradeId
        );
        assert_eq!(map.len(), 1);
        assert_eq!(map.get("tr-1"), Some(TradeStatus::Matched));

        // trade_id 按 trim 后口径作为键
        let obs = map.observe("  tr-1  ", TradeStatus::Matched).unwrap();
        assert_eq!(obs, TradeObservation::Duplicate(TradeStatus::Matched));
        let obs = map.observe(" tr-2 ", TradeStatus::Confirmed).unwrap();
        assert_eq!(obs, TradeObservation::FirstConfirmed);
        assert_eq!(map.get("tr-2"), Some(TradeStatus::Confirmed));
        assert_eq!(map.len(), 2);
    }

    #[test]
    fn test_fifo_evicts_oldest_and_reappearance_is_first_seen() {
        let cap = MAX_KNOWN_TRADE_IDS_PER_TOKEN;
        let mut map = BoundedTradeStateMap::new();
        for i in 0..cap {
            let obs = map
                .observe(&format!("tr-{i}"), TradeStatus::Matched)
                .unwrap();
            assert_eq!(obs, TradeObservation::FirstMatched);
        }
        assert_eq!(map.len(), cap);
        assert!(map.contains("tr-0"));

        // 超出容量：淘汰最老的 tr-0
        let obs = map
            .observe(&format!("tr-{cap}"), TradeStatus::Matched)
            .unwrap();
        assert_eq!(obs, TradeObservation::FirstMatched);
        assert_eq!(map.len(), cap);
        assert_eq!(map.get("tr-0"), None, "最老项应被 FIFO 淘汰");
        assert_eq!(map.get("tr-1"), Some(TradeStatus::Matched));
        assert_eq!(
            map.get(&format!("tr-{cap}")),
            Some(TradeStatus::Matched)
        );

        // 被淘汰后重见视为首次（而非 Duplicate），并淘汰下一个最老项 tr-1
        let obs = map.observe("tr-0", TradeStatus::Matched).unwrap();
        assert_eq!(obs, TradeObservation::FirstMatched);
        assert_eq!(obs.status(), TradeStatus::Matched);
        assert_eq!(map.len(), cap);
        assert_eq!(map.get("tr-0"), Some(TradeStatus::Matched));
        assert_eq!(map.get("tr-1"), None, "再入队应淘汰当时最老项 tr-1");
    }

    #[test]
    fn test_state_upgrade_does_not_refresh_fifo_position() {
        let cap = MAX_KNOWN_TRADE_IDS_PER_TOKEN;
        let mut map = BoundedTradeStateMap::new();
        for i in 0..cap {
            map.observe(&format!("tr-{i}"), TradeStatus::Matched).unwrap();
        }

        // 升级最老项 tr-0：原地更新，不重复入队、不刷新 FIFO 位置
        let obs = map.observe("tr-0", TradeStatus::Confirmed).unwrap();
        assert_eq!(obs, TradeObservation::Confirmed);
        assert_eq!(map.len(), cap);

        // 新项入队仍应淘汰最老项 tr-0（而非别的项）
        map.observe(&format!("tr-{cap}"), TradeStatus::Matched).unwrap();
        assert_eq!(map.len(), cap);
        assert_eq!(map.get("tr-0"), None);
        assert_eq!(map.get("tr-1"), Some(TradeStatus::Matched));
    }

    #[test]
    fn test_observe_trimmed_key_and_error_display() {
        let mut map = BoundedTradeStateMap::default();
        assert!(map.is_empty());
        map.observe(" tr-x ", TradeStatus::Matched).unwrap();
        assert_eq!(map.get("tr-x"), Some(TradeStatus::Matched));
        assert_eq!(map.get(" tr-x "), Some(TradeStatus::Matched));
        assert!(map.contains("tr-x"));

        let err = TradeLifecycleError::EmptyTradeId;
        assert_eq!(err.to_string(), "empty trade_id");
        let err = TradeLifecycleError::InvalidStatus("MINED".to_string());
        assert!(err.to_string().contains("MINED"));
    }

    /// NEX-003 Pass 1B：生命周期 WAL 依赖 TradeStatus 的大写三态 serde 表示（fail-closed）。
    #[test]
    fn test_trade_status_serde_uppercase_roundtrip() {
        for (status, text) in [
            (TradeStatus::Matched, "\"MATCHED\""),
            (TradeStatus::Confirmed, "\"CONFIRMED\""),
            (TradeStatus::Failed, "\"FAILED\""),
        ] {
            assert_eq!(serde_json::to_string(&status).unwrap(), text);
            let parsed: TradeStatus = serde_json::from_str(text).unwrap();
            assert_eq!(parsed, status);
        }
        for invalid in ["\"MINED\"", "\"matched\"", "\"\"", "null"] {
            assert!(
                serde_json::from_str::<TradeStatus>(invalid).is_err(),
                "非法状态 {invalid} 必须反序列化失败"
            );
        }
    }
}
