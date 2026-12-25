//! FillWAL — 耐久成交摄取日志与完整性对账（MT-P3-01）
//!
//! ## 设计契约（Round 06 / Phase 3 第二阶段）
//! 1. **写入顺序**：成交必须先 `append_fill`（含 `flush` + `sync_all`）成功，调用方才允许更新
//!    `FillLedger` / `RiskEngine` / `OrderStore`。`fsync` 失败时不得将成交视为已耐久接收。
//! 2. **记录格式**：单行 JSON（JSONL），字段：`v`（版本）、`seq`（单调序号）、`sha256`（对规范化
//!    负载的 SHA-256 十六进制摘要）、`payload`（[`FillFact`]）。记录以 `\n` 作为严格边界。
//! 3. **启动校验与重放**：逐行校验版本、字段合法性、SHA-256 校验和、序号连续性以及完整行尾 `\n`。
//!    任何损坏、截断或校验和错误均 fail-closed 返回 `Err`。
//! 4. **幂等与冲突检测**：以 `(account_id, trade_id)` 为稳定成交身份。完全相同的重复记录在重放时
//!    幂等跳过；若同一身份的价格、数量、方向、费用、标的或订单号不一致，立即返回内容冲突错误。
//! 5. **能力边界**：WAL 仅能恢复曾被本进程成功接收并 `fsync` 的成交，不能凭空恢复从未接收到的
//!    交易所成交；必须配合 [`reconcile_token_completeness`] 与交易所历史成交对账识别缺口。

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::fast::state_sync::RemoteTrade;
use crate::fast::trade_lifecycle::TradeStatus;

pub const WAL_SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_WAL_MAX_BYTES: u64 = 64 * 1024 * 1024;
pub const DEFAULT_MAX_RETAINED_ARCHIVES: usize = 32;

/// 单笔成交耐久事实。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FillFact {
    pub account_id: String,
    pub trade_id: String,
    pub exchange_order_id: String,
    pub client_order_id: Option<String>,
    pub direction: Option<String>,
    pub token_id: String,
    pub side: String,
    pub limit_price: f64,
    pub filled_price: f64,
    pub size: f64,
    pub fee: f64,
    pub fee_rate_bps: Option<u64>,
    pub filled_at: u64,
}

impl FillFact {
    pub fn validate(&self) -> Result<(), String> {
        if self.account_id.trim().is_empty() {
            return Err("account_id 不能为空".into());
        }
        if self.trade_id.trim().is_empty() {
            return Err("trade_id 不能为空".into());
        }
        if self.exchange_order_id.trim().is_empty() {
            return Err("exchange_order_id 不能为空".into());
        }
        if self.token_id.trim().is_empty() {
            return Err("token_id 不能为空".into());
        }
        if !matches!(self.side.as_str(), "BUY" | "SELL") {
            return Err(format!("非法 side: {}", self.side));
        }
        if let Some(ref dir) = self.direction {
            if !matches!(dir.as_str(), "BUY_YES" | "BUY_NO") {
                return Err(format!("非法 direction: {dir}"));
            }
        }
        if !self.limit_price.is_finite()
            || !self.filled_price.is_finite()
            || !self.size.is_finite()
            || !self.fee.is_finite()
        {
            return Err("价格/数量/费用必须为有限浮点数".into());
        }
        if self.filled_price <= 0.0 || self.limit_price <= 0.0 {
            return Err("成交价与限价必须 > 0".into());
        }
        if self.size <= 0.0 {
            return Err("size 必须 > 0".into());
        }
        if self.fee < 0.0 {
            return Err("fee 不能为负".into());
        }
        if self.filled_at == 0 {
            return Err("filled_at 不能为 0".into());
        }
        Ok(())
    }

    pub fn canonical_json(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|e| format!("序列化 FillFact 失败: {e}"))
    }

    pub fn payload_sha256(&self) -> Result<String, String> {
        let json = self.canonical_json()?;
        Ok(sha256_hex(json.as_bytes()))
    }

    /// 检查与另一条同 `(account_id, trade_id)` 记录的核心账务字段是否一致。
    pub fn conflicts_with(&self, other: &Self) -> Option<String> {
        if self.account_id != other.account_id || self.trade_id != other.trade_id {
            return None;
        }
        if self.token_id != other.token_id {
            return Some(format!(
                "token_id 冲突: {} vs {}",
                self.token_id, other.token_id
            ));
        }
        if self.exchange_order_id != other.exchange_order_id {
            return Some(format!(
                "exchange_order_id 冲突: {} vs {}",
                self.exchange_order_id, other.exchange_order_id
            ));
        }
        if self.side != other.side {
            return Some(format!("side 冲突: {} vs {}", self.side, other.side));
        }
        if self.limit_price.to_bits() != other.limit_price.to_bits() {
            return Some(format!(
                "limit_price 冲突: {} vs {}",
                self.limit_price, other.limit_price
            ));
        }
        if self.filled_price.to_bits() != other.filled_price.to_bits() {
            return Some(format!(
                "filled_price 冲突: {} vs {}",
                self.filled_price, other.filled_price
            ));
        }
        if self.size.to_bits() != other.size.to_bits() {
            return Some(format!("size 冲突: {} vs {}", self.size, other.size));
        }
        if self.fee.to_bits() != other.fee.to_bits() {
            return Some(format!("fee 冲突: {} vs {}", self.fee, other.fee));
        }
        if self.client_order_id != other.client_order_id {
            return Some(format!(
                "client_order_id 冲突: {:?} vs {:?}",
                self.client_order_id, other.client_order_id
            ));
        }
        if self.direction != other.direction {
            return Some(format!(
                "direction 冲突: {:?} vs {:?}",
                self.direction, other.direction
            ));
        }
        if self.fee_rate_bps != other.fee_rate_bps {
            return Some(format!(
                "fee_rate_bps 冲突: {:?} vs {:?}",
                self.fee_rate_bps, other.fee_rate_bps
            ));
        }
        if self.filled_at != other.filled_at {
            return Some(format!(
                "filled_at 冲突: {} vs {}",
                self.filled_at, other.filled_at
            ));
        }
        None
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

/// 单行 WAL 记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalRecord {
    pub v: u32,
    pub seq: u64,
    pub sha256: String,
    pub payload: FillFact,
}

/// 注入策略：生产固定 `Os`，测试可注入写入/同步失败。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncPolicy {
    Os,
    FailFsyncOnce,
    FailFsyncAlways,
    FailDiskFullOnce,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WalAppendError {
    Validation(String),
    Io(String),
    DiskFull(String),
    FsyncFailed(String),
    /// 同 `(account_id, trade_id)` 已存在但事实不一致（P1-01）。
    Conflict(String),
}

impl std::fmt::Display for WalAppendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WalAppendError::Validation(s) => write!(f, "WAL 字段校验失败: {s}"),
            WalAppendError::Io(s) => write!(f, "WAL IO 错误: {s}"),
            WalAppendError::DiskFull(s) => write!(f, "WAL 磁盘空间不足: {s}"),
            WalAppendError::FsyncFailed(s) => write!(f, "WAL fsync 失败: {s}"),
            WalAppendError::Conflict(s) => write!(f, "WAL 成交身份冲突: {s}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WalReplayError {
    Io(String),
    TruncatedRecord {
        line: usize,
        reason: String,
    },
    CorruptRecord {
        line: usize,
        reason: String,
    },
    ChecksumMismatch {
        line: usize,
        expected: String,
        actual: String,
    },
    ConflictingDuplicate {
        trade_id: String,
        first_seq: u64,
        conflicting_seq: u64,
        reason: String,
    },
}

impl std::fmt::Display for WalReplayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WalReplayError::Io(s) => write!(f, "读取 WAL 失败: {s}"),
            WalReplayError::TruncatedRecord { line, reason } => {
                write!(f, "WAL 第 {line} 行截断: {reason}")
            }
            WalReplayError::CorruptRecord { line, reason } => {
                write!(f, "WAL 第 {line} 行损坏: {reason}")
            }
            WalReplayError::ChecksumMismatch {
                line,
                expected,
                actual,
            } => write!(
                f,
                "WAL 第 {line} 行 checksum 不匹配: expected={expected}, actual={actual}"
            ),
            WalReplayError::ConflictingDuplicate {
                trade_id,
                first_seq,
                conflicting_seq,
                reason,
            } => write!(
                f,
                "WAL 成交身份冲突 trade_id={trade_id} (seq {first_seq} vs {conflicting_seq}): {reason}"
            ),
        }
    }
}

/// 每个 `(account_id, token_id)` 的本地摄取水位。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenIngestWatermark {
    pub account_id: String,
    pub token_id: String,
    pub last_seq: u64,
    pub last_trade_id: String,
    pub last_filled_at: u64,
    pub unique_trades: usize,
}

#[derive(Debug, Clone, Default)]
pub struct WalReplayReport {
    pub facts: Vec<FillFact>,
    pub total_records: usize,
    pub duplicates_skipped: usize,
    pub last_seq: u64,
    pub watermarks: HashMap<(String, String), TokenIngestWatermark>,
}

/// 严格校验并重放单个或多个 WAL 文件（按从旧到新顺序传入）。
pub fn replay_and_validate_paths(paths: &[PathBuf]) -> Result<WalReplayReport, WalReplayError> {
    let mut report = WalReplayReport::default();
    let mut by_identity: HashMap<(String, String), (u64, FillFact)> = HashMap::new();
    let mut expected_seq: Option<u64> = None;

    for path in paths {
        if !path.exists() {
            continue;
        }
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|mut f| f.read_to_end(&mut bytes))
            .map_err(|e| WalReplayError::Io(format!("{}: {e}", path.display())))?;

        if bytes.is_empty() {
            continue;
        }
        if *bytes.last().unwrap() != b'\n' {
            let line_count = bytes.iter().filter(|&&b| b == b'\n').count() + 1;
            return Err(WalReplayError::TruncatedRecord {
                line: line_count,
                reason: "文件末尾缺少换行符（疑似半条写入/截断）".into(),
            });
        }

        let content = String::from_utf8(bytes).map_err(|e| WalReplayError::CorruptRecord {
            line: 1,
            reason: format!("非合法 UTF-8: {e}"),
        })?;

        for (idx, raw_line) in content.split('\n').enumerate() {
            let line_no = idx + 1;
            let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
            if line.is_empty() {
                continue;
            }
            let rec: WalRecord =
                serde_json::from_str(line).map_err(|e| WalReplayError::CorruptRecord {
                    line: line_no,
                    reason: format!("JSON 解析失败: {e}"),
                })?;

            if rec.v != WAL_SCHEMA_VERSION {
                return Err(WalReplayError::CorruptRecord {
                    line: line_no,
                    reason: format!("不支持的 WAL 版本: {}", rec.v),
                });
            }
            if rec.seq == 0 {
                return Err(WalReplayError::CorruptRecord {
                    line: line_no,
                    reason: "seq 不能为 0".into(),
                });
            }
            if let Some(exp) = expected_seq {
                if rec.seq != exp {
                    return Err(WalReplayError::CorruptRecord {
                        line: line_no,
                        reason: format!("seq 不连续: 期望 {exp}，实际 {}", rec.seq),
                    });
                }
            }
            expected_seq = Some(rec.seq + 1);

            rec.payload
                .validate()
                .map_err(|e| WalReplayError::CorruptRecord {
                    line: line_no,
                    reason: e,
                })?;

            let computed =
                rec.payload
                    .payload_sha256()
                    .map_err(|e| WalReplayError::CorruptRecord {
                        line: line_no,
                        reason: e,
                    })?;
            if computed != rec.sha256 {
                return Err(WalReplayError::ChecksumMismatch {
                    line: line_no,
                    expected: rec.sha256,
                    actual: computed,
                });
            }

            report.total_records += 1;
            report.last_seq = rec.seq;

            let key = (rec.payload.account_id.clone(), rec.payload.trade_id.clone());
            if let Some((first_seq, existing)) = by_identity.get(&key) {
                if let Some(conflict) = existing.conflicts_with(&rec.payload) {
                    return Err(WalReplayError::ConflictingDuplicate {
                        trade_id: rec.payload.trade_id.clone(),
                        first_seq: *first_seq,
                        conflicting_seq: rec.seq,
                        reason: conflict,
                    });
                }
                report.duplicates_skipped += 1;
                continue;
            }

            let wm_key = (rec.payload.account_id.clone(), rec.payload.token_id.clone());
            let entry = report
                .watermarks
                .entry(wm_key)
                .or_insert_with(|| TokenIngestWatermark {
                    account_id: rec.payload.account_id.clone(),
                    token_id: rec.payload.token_id.clone(),
                    last_seq: rec.seq,
                    last_trade_id: rec.payload.trade_id.clone(),
                    last_filled_at: rec.payload.filled_at,
                    unique_trades: 0,
                });
            entry.last_seq = rec.seq;
            entry.last_trade_id = rec.payload.trade_id.clone();
            if rec.payload.filled_at >= entry.last_filled_at {
                entry.last_filled_at = rec.payload.filled_at;
            }
            entry.unique_trades += 1;

            by_identity.insert(key, (rec.seq, rec.payload.clone()));
            report.facts.push(rec.payload);
        }
    }

    Ok(report)
}

pub fn replay_and_validate(path: impl AsRef<Path>) -> Result<WalReplayReport, WalReplayError> {
    replay_and_validate_paths(&[path.as_ref().to_path_buf()])
}

/// 耐久成交日志写入器。
pub struct FillWal {
    path: PathBuf,
    max_bytes: u64,
    max_archives: usize,
    inner: Mutex<WalInner>,
}

struct WalInner {
    file: File,
    next_seq: u64,
    policy: SyncPolicy,
    /// 已持久化事实索引：`(account_id, trade_id) -> FillFact`（P1-01 幂等/冲突）。
    index: HashMap<(String, String), FillFact>,
}

impl FillWal {
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, String> {
        Self::open_with_options(
            path,
            DEFAULT_WAL_MAX_BYTES,
            DEFAULT_MAX_RETAINED_ARCHIVES,
            SyncPolicy::Os,
        )
    }

    pub fn open_with_options(
        path: impl Into<PathBuf>,
        max_bytes: u64,
        max_archives: usize,
        policy: SyncPolicy,
    ) -> Result<Self, String> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("创建 WAL 目录失败 {}: {e}", parent.display()))?;
            }
        }
        let all_paths = collect_archive_and_active_paths(&path, max_archives);
        let report =
            replay_and_validate_paths(&all_paths).map_err(|e| format!("WAL 启动校验失败: {e}"))?;

        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|e| format!("打开 WAL 文件失败 {}: {e}", path.display()))?;
        file.seek(SeekFrom::End(0))
            .map_err(|e| format!("定位 WAL 文件末尾失败 {}: {e}", path.display()))?;

        Ok(Self {
            path,
            max_bytes: max_bytes.max(512),
            max_archives: max_archives.max(1),
            inner: Mutex::new(WalInner {
                file,
                next_seq: report.last_seq + 1,
                policy,
                index: report
                    .facts
                    .iter()
                    .map(|f| ((f.account_id.clone(), f.trade_id.clone()), f.clone()))
                    .collect(),
            }),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn set_sync_policy(&self, policy: SyncPolicy) {
        self.inner.lock().unwrap().policy = policy;
    }

    /// 追加单笔成交并执行 `fsync`。
    ///
    /// 若写入或 `fsync` 失败：回滚文件尾部到写入前长度，不递增 `seq`，并返回 `Err`。
    pub fn append_fill(&self, fact: &FillFact) -> Result<u64, WalAppendError> {
        fact.validate().map_err(WalAppendError::Validation)?;
        let sha256 = fact.payload_sha256().map_err(WalAppendError::Validation)?;

        let mut guard = self.inner.lock().unwrap();
        let key = (fact.account_id.clone(), fact.trade_id.clone());
        // P1-01：WAL 是成交事实的耐久权威；同身份同事实 → Duplicate（不再追加），
        // 同身份异事实 → Conflict（禁止把冲突当 Duplicate）。
        if let Some(existing) = guard.index.get(&key) {
            return match existing.conflicts_with(fact) {
                Some(reason) => Err(WalAppendError::Conflict(format!(
                    "trade_id={} {reason}",
                    fact.trade_id
                ))),
                None => Ok(0),
            };
        }
        self.rotate_locked_if_needed(&mut guard)?;

        let seq = guard.next_seq;
        let rec = WalRecord {
            v: WAL_SCHEMA_VERSION,
            seq,
            sha256,
            payload: fact.clone(),
        };
        let mut encoded = serde_json::to_vec(&rec)
            .map_err(|e| WalAppendError::Validation(format!("序列化记录失败: {e}")))?;
        encoded.push(b'\n');

        let start_len = guard
            .file
            .metadata()
            .map_err(|e| WalAppendError::Io(format!("读取 WAL 元数据失败: {e}")))?
            .len();

        if guard.policy == SyncPolicy::FailDiskFullOnce {
            guard.policy = SyncPolicy::Os;
            return Err(WalAppendError::DiskFull("模拟磁盘空间不足".into()));
        }

        guard
            .file
            .seek(SeekFrom::Start(start_len))
            .map_err(|e| WalAppendError::Io(format!("定位 WAL 写入偏移失败: {e}")))?;

        if let Err(e) = guard
            .file
            .write_all(&encoded)
            .and_then(|_| guard.file.flush())
        {
            let _ = guard.file.set_len(start_len);
            let _ = guard.file.seek(SeekFrom::Start(start_len));
            return Err(WalAppendError::Io(format!("写入 WAL 失败: {e}")));
        }

        let sync_res = match guard.policy {
            SyncPolicy::Os => guard.file.sync_all().map_err(|e| e.to_string()),
            SyncPolicy::FailFsyncOnce => {
                guard.policy = SyncPolicy::Os;
                Err("模拟单次 fsync 失败".into())
            }
            SyncPolicy::FailFsyncAlways => Err("模拟持续 fsync 失败".into()),
            SyncPolicy::FailDiskFullOnce => unreachable!(),
        };

        if let Err(reason) = sync_res {
            guard
                .file
                .set_len(start_len)
                .map_err(|e| WalAppendError::Io(format!("fsync 失败且回滚 WAL 长度失败: {e}")))?;
            let _ = guard.file.seek(SeekFrom::Start(start_len));
            return Err(WalAppendError::FsyncFailed(reason));
        }

        guard.index.insert(key, fact.clone());
        guard.next_seq += 1;
        Ok(seq)
    }

    pub fn replay_all(&self) -> Result<WalReplayReport, WalReplayError> {
        let _guard = self.inner.lock().unwrap();
        let paths = collect_archive_and_active_paths(&self.path, self.max_archives);
        replay_and_validate_paths(&paths)
    }

    fn rotate_locked_if_needed(&self, guard: &mut WalInner) -> Result<(), WalAppendError> {
        let len = guard
            .file
            .metadata()
            .map_err(|e| WalAppendError::Io(format!("读取 WAL 长度失败: {e}")))?
            .len();
        if len < self.max_bytes {
            return Ok(());
        }
        guard
            .file
            .sync_all()
            .map_err(|e| WalAppendError::FsyncFailed(format!("轮转前 fsync 失败: {e}")))?;

        // R7-REV-004 / T-03：没有持久化投影水位时，禁止覆盖最旧归档。
        // 槽位饱和意味着下一次 rename 会删除 .max_archives 中的事实；
        // 在无法证明该归档已投影前必须 fail-closed（停新单），而不是静默丢失。
        let oldest = archive_path(&self.path, self.max_archives);
        if oldest.exists() {
            return Err(WalAppendError::Io(format!(
                "WAL 归档饱和（{} 个）且无法证明已投影，拒绝轮转以避免覆盖未投影成交事实: {}",
                self.max_archives,
                oldest.display()
            )));
        }

        for idx in (1..self.max_archives).rev() {
            let src = archive_path(&self.path, idx);
            let dst = archive_path(&self.path, idx + 1);
            if src.exists() {
                std::fs::rename(&src, &dst).map_err(|e| {
                    WalAppendError::Io(format!(
                        "轮转重命名 {} -> {} 失败: {e}",
                        src.display(),
                        dst.display()
                    ))
                })?;
            }
        }
        let first_archive = archive_path(&self.path, 1);
        std::fs::rename(&self.path, &first_archive).map_err(|e| {
            WalAppendError::Io(format!(
                "轮转活动 WAL -> {} 失败: {e}",
                first_archive.display()
            ))
        })?;

        guard.file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&self.path)
            .map_err(|e| WalAppendError::Io(format!("创建新 WAL 文件失败: {e}")))?;
        Ok(())
    }

    /// 仅当某归档内全部记录的 `seq <= durable_projected_seq` 时才允许安全清理该归档。
    pub fn cleanup_projected_archives(
        &self,
        durable_projected_seq: u64,
    ) -> Result<usize, WalReplayError> {
        let _guard = self.inner.lock().unwrap();
        let mut removed = 0usize;
        for idx in (1..=self.max_archives).rev() {
            let arch = archive_path(&self.path, idx);
            if !arch.exists() {
                continue;
            }
            let rep = replay_and_validate(&arch)?;
            if rep.total_records > 0 && rep.last_seq <= durable_projected_seq {
                std::fs::remove_file(&arch).map_err(|e| {
                    WalReplayError::Io(format!("删除已投影归档 {} 失败: {e}", arch.display()))
                })?;
                removed += 1;
            }
        }
        Ok(removed)
    }
}

pub fn archive_path(base: &Path, index: usize) -> PathBuf {
    let mut s = base.as_os_str().to_os_string();
    s.push(format!(".{index}"));
    PathBuf::from(s)
}

fn collect_archive_and_active_paths(base: &Path, max_archives: usize) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for idx in (1..=max_archives).rev() {
        let p = archive_path(base, idx);
        if p.exists() {
            paths.push(p);
        }
    }
    paths.push(base.to_path_buf());
    paths
}

// ============================================================================
// Trade 生命周期 WAL（NEX-003 Pass 1B）
// ============================================================================
//
// 独立于既有 `FillWal`（成交事实 `FillFact`）的独立文件/数据结构：
// 只记录 Trade 状态跃迁事实（`account_id` / `trade_id` / `status`），不改变旧 WAL 的
// 任何字段、canonical JSON、checksum、schema version 或重放逻辑。
// 记录格式仍为单行 JSON + `\n`：`v` / `seq` / `sha256` / `payload`。

/// 生命周期 WAL 记录 schema 版本（与成交事实 WAL 的 [`WAL_SCHEMA_VERSION`] 独立）。
pub const LIFECYCLE_WAL_SCHEMA_VERSION: u32 = 1;

/// 单条 Trade 生命周期事实（生命周期 WAL payload）。
///
/// `status` 经 [`TradeStatus`] 的 serde 表示固定序列化为大写三态字符串
/// （`MATCHED` / `CONFIRMED` / `FAILED`），未知/非法字符串反序列化即失败。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TradeLifecycleFact {
    pub account_id: String,
    pub trade_id: String,
    pub status: TradeStatus,
}

impl TradeLifecycleFact {
    pub fn new(
        account_id: impl Into<String>,
        trade_id: impl Into<String>,
        status: TradeStatus,
    ) -> Self {
        Self {
            account_id: account_id.into(),
            trade_id: trade_id.into(),
            status,
        }
    }

    /// 校验必填身份字段非空（trim 后非空）。
    pub fn validate(&self) -> Result<(), String> {
        if self.account_id.trim().is_empty() {
            return Err("account_id 不能为空".into());
        }
        if self.trade_id.trim().is_empty() {
            return Err("trade_id 不能为空".into());
        }
        Ok(())
    }

    /// 确定性 payload JSON（字段顺序由结构体定义固定）。
    pub fn canonical_json(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|e| format!("序列化 TradeLifecycleFact 失败: {e}"))
    }

    pub fn payload_sha256(&self) -> Result<String, String> {
        let json = self.canonical_json()?;
        Ok(sha256_hex(json.as_bytes()))
    }
}

/// 生命周期 WAL 单行记录。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LifecycleWalRecord {
    pub v: u32,
    pub seq: u64,
    pub sha256: String,
    pub payload: TradeLifecycleFact,
}

/// 生命周期 WAL 严格重放报告。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LifecycleWalReplayReport {
    /// 按文件顺序的有效生命周期事实（每条记录一次跃迁）。
    pub records: Vec<TradeLifecycleFact>,
    pub total_records: usize,
    pub last_seq: u64,
    /// 每个 `(account_id, trade_id)` 的最新状态。
    pub latest_statuses: HashMap<(String, String), TradeStatus>,
}

/// 判断一次生命周期观察是否应追加到 WAL。
///
/// - `Ok(true)`：合法新状态/合法跃迁，应追加；
/// - `Ok(false)`：幂等忽略（同态重复，或 `CONFIRMED` 后迟到 `MATCHED`），不追加；
/// - `Err(reason)`：矛盾跃迁（fail-closed，不追加、不覆盖旧事实）。
fn lifecycle_transition_allows_append(
    current: Option<TradeStatus>,
    incoming: TradeStatus,
) -> Result<bool, String> {
    match current {
        None => Ok(true),
        Some(c) if c == incoming => Ok(false),
        Some(TradeStatus::Matched)
            if matches!(incoming, TradeStatus::Confirmed | TradeStatus::Failed) =>
        {
            Ok(true)
        }
        Some(TradeStatus::Confirmed) if incoming == TradeStatus::Matched => Ok(false),
        Some(c) => Err(format!("状态跃迁冲突: {c} -> {incoming}")),
    }
}

/// 严格校验并重放单个生命周期 WAL 文件。
///
/// 校验项：UTF-8、末尾 `\n`、JSON 结构、未知版本、`seq` 从 1 连续递增、payload 身份非空、
/// SHA-256 校验和、状态跃迁合法性。任何损坏/截断/校验和错误/矛盾或不应写入的重复记录
/// 均 fail-closed 返回 `Err`。
pub fn replay_lifecycle_wal(
    path: impl AsRef<Path>,
) -> Result<LifecycleWalReplayReport, WalReplayError> {
    let path = path.as_ref();
    let mut report = LifecycleWalReplayReport::default();
    if !path.exists() {
        return Ok(report);
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|mut f| f.read_to_end(&mut bytes))
        .map_err(|e| WalReplayError::Io(format!("{}: {e}", path.display())))?;
    if bytes.is_empty() {
        return Ok(report);
    }
    if *bytes.last().unwrap() != b'\n' {
        let line_count = bytes.iter().filter(|&&b| b == b'\n').count() + 1;
        return Err(WalReplayError::TruncatedRecord {
            line: line_count,
            reason: "文件末尾缺少换行符（疑似半条写入/截断）".into(),
        });
    }
    let content = String::from_utf8(bytes).map_err(|e| WalReplayError::CorruptRecord {
        line: 1,
        reason: format!("非合法 UTF-8: {e}"),
    })?;

    let mut expected_seq: u64 = 1;
    // 当前状态对应的最近记录 seq（用于冲突报告）。
    let mut status_seq: HashMap<(String, String), u64> = HashMap::new();

    for (idx, raw_line) in content.split('\n').enumerate() {
        let line_no = idx + 1;
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.is_empty() {
            continue;
        }
        let rec: LifecycleWalRecord =
            serde_json::from_str(line).map_err(|e| WalReplayError::CorruptRecord {
                line: line_no,
                reason: format!("JSON 解析失败: {e}"),
            })?;

        if rec.v != LIFECYCLE_WAL_SCHEMA_VERSION {
            return Err(WalReplayError::CorruptRecord {
                line: line_no,
                reason: format!("不支持的生命周期 WAL 版本: {}", rec.v),
            });
        }
        if rec.seq != expected_seq {
            return Err(WalReplayError::CorruptRecord {
                line: line_no,
                reason: format!("seq 不连续: 期望 {expected_seq}，实际 {}", rec.seq),
            });
        }
        rec.payload
            .validate()
            .map_err(|e| WalReplayError::CorruptRecord {
                line: line_no,
                reason: e,
            })?;

        let computed =
            rec.payload
                .payload_sha256()
                .map_err(|e| WalReplayError::CorruptRecord {
                    line: line_no,
                    reason: e,
                })?;
        if computed != rec.sha256 {
            return Err(WalReplayError::ChecksumMismatch {
                line: line_no,
                expected: rec.sha256,
                actual: computed,
            });
        }

        let key = (
            rec.payload.account_id.clone(),
            rec.payload.trade_id.clone(),
        );
        let current = report.latest_statuses.get(&key).copied();
        match lifecycle_transition_allows_append(current, rec.payload.status) {
            Ok(true) => {
                report
                    .latest_statuses
                    .insert(key.clone(), rec.payload.status);
                status_seq.insert(key, rec.seq);
            }
            Ok(false) => {
                let first_seq = status_seq.get(&key).copied().unwrap_or(rec.seq);
                return Err(WalReplayError::ConflictingDuplicate {
                    trade_id: rec.payload.trade_id.clone(),
                    first_seq,
                    conflicting_seq: rec.seq,
                    reason: format!(
                        "生命周期 WAL 不应包含幂等忽略记录（{} -> {}）",
                        current
                            .map(|s| s.as_str())
                            .unwrap_or("NONE"),
                        rec.payload.status
                    ),
                });
            }
            Err(reason) => {
                let first_seq = status_seq.get(&key).copied().unwrap_or(rec.seq);
                return Err(WalReplayError::ConflictingDuplicate {
                    trade_id: rec.payload.trade_id.clone(),
                    first_seq,
                    conflicting_seq: rec.seq,
                    reason,
                });
            }
        }

        expected_seq += 1;
        report.total_records += 1;
        report.last_seq = rec.seq;
        report.records.push(rec.payload);
    }

    Ok(report)
}

/// 独立 Trade 生命周期 WAL 写入器（NEX-003 Pass 1B）。
///
/// 只追加合法状态跃迁；同态重复与 `CONFIRMED` 后迟到 `MATCHED` 返回 `Ok(0)` 不写行；
/// 矛盾跃迁返回 [`WalAppendError::Conflict`]。`fsync` / 写入失败回滚文件长度、不递增 seq。
pub struct TradeLifecycleWal {
    path: PathBuf,
    inner: Mutex<LifecycleWalInner>,
}

struct LifecycleWalInner {
    file: File,
    next_seq: u64,
    policy: SyncPolicy,
    /// 已持久化状态索引：`(account_id, trade_id) -> 最新 TradeStatus`。
    index: HashMap<(String, String), TradeStatus>,
}

impl TradeLifecycleWal {
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, String> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("创建生命周期 WAL 目录失败 {}: {e}", parent.display()))?;
            }
        }
        let report = replay_lifecycle_wal(&path)
            .map_err(|e| format!("生命周期 WAL 启动校验失败: {e}"))?;

        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|e| format!("打开生命周期 WAL 文件失败 {}: {e}", path.display()))?;
        file.seek(SeekFrom::End(0))
            .map_err(|e| format!("定位生命周期 WAL 文件末尾失败 {}: {e}", path.display()))?;

        let index = report
            .records
            .iter()
            .map(|f| {
                (
                    (f.account_id.clone(), f.trade_id.clone()),
                    f.status,
                )
            })
            .collect();

        Ok(Self {
            path,
            inner: Mutex::new(LifecycleWalInner {
                file,
                next_seq: report.last_seq + 1,
                policy: SyncPolicy::Os,
                index,
            }),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn set_sync_policy(&self, policy: SyncPolicy) {
        self.inner.lock().unwrap().policy = policy;
    }

    /// 查询已持久化索引中的最新状态（只读内存索引，不读盘）。
    pub fn latest_status(&self, account_id: &str, trade_id: &str) -> Option<TradeStatus> {
        self.inner
            .lock()
            .unwrap()
            .index
            .get(&(account_id.to_string(), trade_id.to_string()))
            .copied()
    }

    /// 追加一条生命周期事件并 `fsync`。
    ///
    /// 返回新记录的 `seq`；幂等忽略（同态重复 / `CONFIRMED` 后迟到 `MATCHED`）返回 `Ok(0)`。
    /// 校验失败、矛盾跃迁、写入失败或 `fsync` 失败均返回 `Err`，且不污染文件/seq/索引。
    pub fn append_event(&self, fact: &TradeLifecycleFact) -> Result<u64, WalAppendError> {
        fact.validate().map_err(WalAppendError::Validation)?;
        let sha256 = fact
            .payload_sha256()
            .map_err(WalAppendError::Validation)?;

        let mut guard = self.inner.lock().unwrap();
        let key = (fact.account_id.clone(), fact.trade_id.clone());
        match lifecycle_transition_allows_append(guard.index.get(&key).copied(), fact.status) {
            Ok(true) => {}
            Ok(false) => return Ok(0),
            Err(reason) => {
                return Err(WalAppendError::Conflict(format!(
                    "trade_id={} {reason}",
                    fact.trade_id
                )));
            }
        }

        let seq = guard.next_seq;
        let rec = LifecycleWalRecord {
            v: LIFECYCLE_WAL_SCHEMA_VERSION,
            seq,
            sha256,
            payload: fact.clone(),
        };
        let mut encoded = serde_json::to_vec(&rec)
            .map_err(|e| WalAppendError::Validation(format!("序列化生命周期记录失败: {e}")))?;
        encoded.push(b'\n');

        let start_len = guard
            .file
            .metadata()
            .map_err(|e| WalAppendError::Io(format!("读取生命周期 WAL 元数据失败: {e}")))?
            .len();

        if guard.policy == SyncPolicy::FailDiskFullOnce {
            guard.policy = SyncPolicy::Os;
            return Err(WalAppendError::DiskFull("模拟磁盘空间不足".into()));
        }

        guard
            .file
            .seek(SeekFrom::Start(start_len))
            .map_err(|e| WalAppendError::Io(format!("定位生命周期 WAL 写入偏移失败: {e}")))?;

        if let Err(e) = guard
            .file
            .write_all(&encoded)
            .and_then(|_| guard.file.flush())
        {
            let _ = guard.file.set_len(start_len);
            let _ = guard.file.seek(SeekFrom::Start(start_len));
            return Err(WalAppendError::Io(format!("写入生命周期 WAL 失败: {e}")));
        }

        let sync_res = match guard.policy {
            SyncPolicy::Os => guard.file.sync_all().map_err(|e| e.to_string()),
            SyncPolicy::FailFsyncOnce => {
                guard.policy = SyncPolicy::Os;
                Err("模拟单次 fsync 失败".into())
            }
            SyncPolicy::FailFsyncAlways => Err("模拟持续 fsync 失败".into()),
            SyncPolicy::FailDiskFullOnce => unreachable!(),
        };

        if let Err(reason) = sync_res {
            guard.file.set_len(start_len).map_err(|e| {
                WalAppendError::Io(format!("fsync 失败且回滚生命周期 WAL 长度失败: {e}"))
            })?;
            let _ = guard.file.seek(SeekFrom::Start(start_len));
            return Err(WalAppendError::FsyncFailed(reason));
        }

        guard.index.insert(key, fact.status);
        guard.next_seq += 1;
        Ok(seq)
    }

    /// 严格重放当前生命周期 WAL 文件（持锁，与追加互斥）。
    pub fn replay_all(&self) -> Result<LifecycleWalReplayReport, WalReplayError> {
        let _guard = self.inner.lock().unwrap();
        replay_lifecycle_wal(&self.path)
    }
}

// ============================================================================
// 摄取完整性判定（WAL 水位 vs 交易所对账）
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IngestCompleteness {
    Complete {
        watermark: Option<TokenIngestWatermark>,
    },
    Gap {
        reason: String,
    },
    Unknown {
        reason: String,
    },
}

impl IngestCompleteness {
    pub fn is_complete(&self) -> bool {
        matches!(self, IngestCompleteness::Complete { .. })
    }
}

/// 对比本地已耐久化的 WAL 事实与交易所成交列表，判断指定 `(account_id, token_id)` 是否完整。
///
/// - 交易所查询失败 / 权限不足 / 历史窗口不完整 → `Unknown`（调用方必须 fail-closed）；
/// - 交易所存在本地未记录的 `trade_id`，或同 `trade_id` 关键字段不一致 → `Gap`（fail-closed）；
/// - 全部远端成交均在本地耐久存在且一致 → `Complete`。
pub fn reconcile_token_completeness(
    account_id: &str,
    token_id: &str,
    wal_report: &WalReplayReport,
    exchange_trades: Result<&[RemoteTrade], &str>,
    exchange_history_complete: bool,
) -> IngestCompleteness {
    let remote = match exchange_trades {
        Ok(list) => list,
        Err(err) => {
            return IngestCompleteness::Unknown {
                reason: format!("交易所成交查询失败或权限不足: {err}"),
            };
        }
    };
    if !exchange_history_complete {
        return IngestCompleteness::Unknown {
            reason: format!("token={token_id} 交易所历史窗口或分页不完整"),
        };
    }

    let local_by_trade: HashMap<&str, &FillFact> = wal_report
        .facts
        .iter()
        .filter(|f| f.account_id == account_id && f.token_id == token_id)
        .map(|f| (f.trade_id.as_str(), f))
        .collect();

    for rt in remote.iter().filter(|t| t.asset_id == token_id) {
        let tid = rt.id.trim();
        if tid.is_empty() {
            return IngestCompleteness::Gap {
                reason: format!("token={token_id} 远端成交缺少 trade_id"),
            };
        }
        let Some(local) = local_by_trade.get(tid) else {
            return IngestCompleteness::Gap {
                reason: format!("token={token_id} 本地 WAL 缺失远端成交 trade_id={tid}"),
            };
        };
        let Ok(r_price) = rt.price() else {
            return IngestCompleteness::Gap {
                reason: format!("token={token_id} 远端成交 trade_id={tid} 价格非法"),
            };
        };
        let Ok(r_size) = rt.size() else {
            return IngestCompleteness::Gap {
                reason: format!("token={token_id} 远端成交 trade_id={tid} 数量非法"),
            };
        };
        if (local.filled_price - r_price).abs() > 1e-9 || (local.size - r_size).abs() > 1e-9 {
            return IngestCompleteness::Gap {
                reason: format!(
                    "token={token_id} 成交 trade_id={tid} 本地与远端价量不一致: local=({}, {}) remote=({}, {})",
                    local.filled_price, local.size, r_price, r_size
                ),
            };
        }
    }

    let watermark = wal_report
        .watermarks
        .get(&(account_id.to_string(), token_id.to_string()))
        .cloned();
    IngestCompleteness::Complete { watermark }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_fact(trade_id: &str, price: f64, size: f64) -> FillFact {
        FillFact {
            account_id: "default".into(),
            trade_id: trade_id.into(),
            exchange_order_id: format!("ex-{trade_id}"),
            client_order_id: Some(format!("cli-{trade_id}")),
            direction: Some("BUY_YES".into()),
            token_id: "tok-1".into(),
            side: "BUY".into(),
            limit_price: price,
            filled_price: price,
            size,
            fee: 0.0,
            fee_rate_bps: Some(0),
            filled_at: 1_700_000_100,
        }
    }

    #[test]
    fn test_wal_append_fsync_failure_and_disk_full_do_not_accept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fills.wal");
        let wal = FillWal::open(&path).unwrap();

        wal.set_sync_policy(SyncPolicy::FailFsyncOnce);
        let err = wal.append_fill(&sample_fact("t1", 0.5, 10.0)).unwrap_err();
        assert!(matches!(err, WalAppendError::FsyncFailed(_)));

        let rep = wal.replay_all().unwrap();
        assert!(rep.facts.is_empty());

        wal.set_sync_policy(SyncPolicy::FailDiskFullOnce);
        let err2 = wal.append_fill(&sample_fact("t1", 0.5, 10.0)).unwrap_err();
        assert!(matches!(err2, WalAppendError::DiskFull(_)));
        assert!(wal.replay_all().unwrap().facts.is_empty());

        let seq = wal.append_fill(&sample_fact("t1", 0.5, 10.0)).unwrap();
        assert_eq!(seq, 1);
        let rep2 = wal.replay_all().unwrap();
        assert_eq!(rep2.facts.len(), 1);
        assert_eq!(rep2.facts[0].trade_id, "t1");
    }

    #[test]
    fn test_wal_truncation_and_checksum_error_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fills.wal");
        let wal = FillWal::open(&path).unwrap();
        wal.append_fill(&sample_fact("t1", 0.5, 10.0)).unwrap();

        let content = std::fs::read_to_string(&path).unwrap();
        let tampered = content.replace("\"size\":10.0", "\"size\":99.0");
        let bad_checksum_path = dir.path().join("bad_checksum.wal");
        std::fs::write(&bad_checksum_path, tampered).unwrap();
        assert!(matches!(
            replay_and_validate(&bad_checksum_path),
            Err(WalReplayError::ChecksumMismatch { line: 1, .. })
        ));

        let mut raw = std::fs::read(&path).unwrap();
        raw.pop();
        let truncated_path = dir.path().join("truncated.wal");
        std::fs::write(&truncated_path, &raw).unwrap();
        assert!(matches!(
            replay_and_validate(&truncated_path),
            Err(WalReplayError::TruncatedRecord { line: 1, .. })
        ));
    }

    #[test]
    fn test_wal_idempotent_duplicate_and_conflict_detection() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fills.wal");
        let wal = FillWal::open(&path).unwrap();

        let f1 = sample_fact("t-dup", 0.5, 10.0);
        wal.append_fill(&f1).unwrap();
        // P1-01：同身份同事实 → Duplicate（不再追加记录）。
        assert_eq!(wal.append_fill(&f1).unwrap(), 0);

        let rep = wal.replay_all().unwrap();
        assert_eq!(rep.total_records, 1);
        assert_eq!(rep.duplicates_skipped, 0);
        assert_eq!(rep.facts.len(), 1);

        let mut conflicting = f1.clone();
        conflicting.filled_price = 0.6;
        assert!(matches!(
            wal.append_fill(&conflicting),
            Err(WalAppendError::Conflict(_))
        ));
        assert_eq!(wal.replay_all().unwrap().facts.len(), 1);

        // P1-01：client_order_id / direction / fee_rate_bps 同样参与身份比较。
        let mut client = f1.clone();
        client.client_order_id = Some("cli-other".into());
        assert!(matches!(
            wal.append_fill(&client),
            Err(WalAppendError::Conflict(_))
        ));
        let mut direction = f1.clone();
        direction.direction = Some("BUY_NO".into());
        assert!(matches!(
            wal.append_fill(&direction),
            Err(WalAppendError::Conflict(_))
        ));
        let mut fee_rate = f1.clone();
        fee_rate.fee_rate_bps = Some(10);
        assert!(matches!(
            wal.append_fill(&fee_rate),
            Err(WalAppendError::Conflict(_))
        ));
        assert_eq!(wal.replay_all().unwrap().facts.len(), 1);
    }

    #[test]
    fn test_wal_rotation_and_safe_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fills.wal");
        let wal = FillWal::open_with_options(&path, 512, 4, SyncPolicy::Os).unwrap();

        for i in 1..=6 {
            wal.append_fill(&sample_fact(&format!("t-{i}"), 0.5, 10.0))
                .unwrap();
        }
        assert!(archive_path(&path, 1).exists(), "超过阈值应产生归档 .1");

        let rep = wal.replay_all().unwrap();
        assert_eq!(rep.facts.len(), 6);
        assert_eq!(rep.last_seq, 6);

        assert_eq!(wal.cleanup_projected_archives(0).unwrap(), 0);
        assert!(archive_path(&path, 1).exists());

        let removed = wal.cleanup_projected_archives(6).unwrap();
        assert!(removed >= 1);
    }

    /// R7-REV-004 / T-03：归档饱和且无法证明已投影时，轮转必须 fail-closed，
    /// 不得覆盖最旧归档（否则未投影成交事实被静默删除）。
    #[test]
    fn test_wal_rotation_refuses_to_overwrite_unprojected_archive() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fills.wal");
        // max_bytes 下界为 512；max_archives=2，写满后第 3 次轮转会覆盖 .2。
        let wal = FillWal::open_with_options(&path, 512, 2, SyncPolicy::Os).unwrap();

        let mut written = 0usize;
        while !archive_path(&path, 2).exists() {
            written += 1;
            assert!(written < 100, "未能进入归档饱和状态");
            wal.append_fill(&sample_fact(&format!("t-{written}"), 0.5, 10.0))
                .unwrap_or_else(|e| panic!("饱和前写入不应失败: {e:?}"));
        }

        // 饱和后：既有事实完整（含最旧 t-1），下一次 append 必须拒绝。
        let rep = wal.replay_all().unwrap();
        assert_eq!(rep.facts.len(), written);
        let trades: Vec<&str> = rep.facts.iter().map(|f| f.trade_id.as_str()).collect();
        assert_eq!(trades.first().copied(), Some("t-1"), "最旧事实不得被覆盖");

        // 饱和后：继续写入，直到下一次需要轮转时必须被拒绝。
        let mut ok_count = written;
        let overflow = loop {
            ok_count += 1;
            assert!(ok_count < 200, "未能触发饱和轮转失败");
            match wal.append_fill(&sample_fact(&format!("t-{ok_count}"), 0.5, 10.0)) {
                Ok(_) => {}
                Err(e) => break e,
            }
        };
        match overflow {
            WalAppendError::Io(msg) => assert!(
                msg.contains("归档饱和"),
                "必须是明确的饱和 fail-closed: {msg}"
            ),
            other => panic!("期望 Io(归档饱和)，实际: {other:?}"),
        }

        // 失败后既有事实仍完整（含最旧 t-1），且没有多写一条。
        let rep2 = wal.replay_all().unwrap();
        assert_eq!(
            rep2.facts.len(),
            ok_count - 1,
            "轮转失败不得丢失既有事实，也不得写入失败记录"
        );
        let trades: Vec<&str> = rep2.facts.iter().map(|f| f.trade_id.as_str()).collect();
        assert_eq!(trades.first().copied(), Some("t-1"), "最旧事实不得被覆盖");

        // 只有在提供“已投影到 last_seq”的证据后，清理归档才允许释放槽位。
        let removed = wal.cleanup_projected_archives(rep2.last_seq).unwrap();
        assert!(removed >= 1, "已投影归档应可清理");
        wal.append_fill(&sample_fact("t-after-cleanup", 0.5, 10.0))
            .unwrap();
        let after = wal.replay_all().unwrap();
        assert!(
            after.facts.iter().any(|f| f.trade_id == "t-after-cleanup"),
            "释放槽位后必须能继续写入"
        );
    }

    #[test]
    fn test_reconcile_completeness_detects_missing_and_unknown() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fills.wal");
        let wal = FillWal::open(&path).unwrap();
        wal.append_fill(&sample_fact("t1", 0.5, 10.0)).unwrap();
        let rep = wal.replay_all().unwrap();

        let remote_ok = vec![RemoteTrade {
            id: "t1".into(),
            taker_order_id: "ex-t1".into(),
            maker_order_id: String::new(),
            side: "BUY".into(),
            price: serde_json::json!("0.5"),
            size: serde_json::json!("10.0"),
            asset_id: "tok-1".into(),
            // NEX-003 Stage 2A：RemoteTrade 新增 status 字段（测试构造最小适配）。
            status: "MATCHED".into(),
        }];
        assert!(
            reconcile_token_completeness("default", "tok-1", &rep, Ok(&remote_ok), true)
                .is_complete()
        );

        let mut remote_gap = remote_ok.clone();
        remote_gap.push(RemoteTrade {
            id: "t-missing".into(),
            taker_order_id: "ex-2".into(),
            maker_order_id: String::new(),
            side: "BUY".into(),
            price: serde_json::json!("0.5"),
            size: serde_json::json!("5.0"),
            asset_id: "tok-1".into(),
            // NEX-003 Stage 2A：RemoteTrade 新增 status 字段（测试构造最小适配）。
            status: "MATCHED".into(),
        });
        assert!(matches!(
            reconcile_token_completeness("default", "tok-1", &rep, Ok(&remote_gap), true),
            IngestCompleteness::Gap { .. }
        ));

        assert!(matches!(
            reconcile_token_completeness("default", "tok-1", &rep, Err("401 unauthorized"), true),
            IngestCompleteness::Unknown { .. }
        ));
        assert!(matches!(
            reconcile_token_completeness("default", "tok-1", &rep, Ok(&remote_ok), false),
            IngestCompleteness::Unknown { .. }
        ));
    }

    // ── NEX-003 Pass 1B：独立 Trade 生命周期 WAL ──

    fn lc(account: &str, trade: &str, status: TradeStatus) -> TradeLifecycleFact {
        TradeLifecycleFact::new(account, trade, status)
    }

    fn encode_lifecycle_line(seq: u64, fact: &TradeLifecycleFact) -> String {
        let rec = LifecycleWalRecord {
            v: LIFECYCLE_WAL_SCHEMA_VERSION,
            seq,
            sha256: fact.payload_sha256().unwrap(),
            payload: fact.clone(),
        };
        format!("{}\n", serde_json::to_string(&rec).unwrap())
    }

    #[test]
    fn test_lifecycle_wal_append_and_replay_transitions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("trade_lifecycle.wal");
        let wal = TradeLifecycleWal::open(&path).unwrap();
        assert_eq!(wal.path(), path.as_path());

        assert_eq!(
            wal.append_event(&lc("acc", "tr-1", TradeStatus::Matched)).unwrap(),
            1
        );
        assert_eq!(
            wal.append_event(&lc("acc", "tr-1", TradeStatus::Confirmed)).unwrap(),
            2
        );
        assert_eq!(
            wal.append_event(&lc("acc", "tr-2", TradeStatus::Matched)).unwrap(),
            3
        );
        assert_eq!(
            wal.append_event(&lc("acc", "tr-2", TradeStatus::Failed)).unwrap(),
            4
        );
        // 首次直接见 CONFIRMED / FAILED
        assert_eq!(
            wal.append_event(&lc("acc", "tr-3", TradeStatus::Confirmed)).unwrap(),
            5
        );
        assert_eq!(
            wal.append_event(&lc("acc", "tr-4", TradeStatus::Failed)).unwrap(),
            6
        );

        let rep = wal.replay_all().unwrap();
        assert_eq!(rep.total_records, 6);
        assert_eq!(rep.records.len(), 6);
        assert_eq!(rep.last_seq, 6);
        let observed: Vec<(&str, TradeStatus)> = rep
            .records
            .iter()
            .map(|r| (r.trade_id.as_str(), r.status))
            .collect();
        assert_eq!(
            observed,
            vec![
                ("tr-1", TradeStatus::Matched),
                ("tr-1", TradeStatus::Confirmed),
                ("tr-2", TradeStatus::Matched),
                ("tr-2", TradeStatus::Failed),
                ("tr-3", TradeStatus::Confirmed),
                ("tr-4", TradeStatus::Failed),
            ]
        );
        let latest = |t: &str| rep.latest_statuses.get(&("acc".to_string(), t.to_string())).copied();
        assert_eq!(latest("tr-1"), Some(TradeStatus::Confirmed));
        assert_eq!(latest("tr-2"), Some(TradeStatus::Failed));
        assert_eq!(latest("tr-3"), Some(TradeStatus::Confirmed));
        assert_eq!(latest("tr-4"), Some(TradeStatus::Failed));
        assert_eq!(rep.latest_statuses.len(), 4);
        assert_eq!(wal.latest_status("acc", "tr-1"), Some(TradeStatus::Confirmed));
        assert_eq!(wal.latest_status("acc", "missing"), None);

        // 落盘格式：单行 JSON + `\n`，含 v/seq/sha256/payload，status 为大写三态字符串
        let content = std::fs::read_to_string(&path).unwrap();
        assert_eq!(content.matches('\n').count(), 6);
        let first_line = content.lines().next().unwrap();
        let v: serde_json::Value = serde_json::from_str(first_line).unwrap();
        assert_eq!(v["v"].as_u64(), Some(LIFECYCLE_WAL_SCHEMA_VERSION as u64));
        assert_eq!(v["seq"].as_u64(), Some(1));
        assert_eq!(v["payload"]["account_id"], "acc");
        assert_eq!(v["payload"]["trade_id"], "tr-1");
        assert_eq!(v["payload"]["status"], "MATCHED");
        assert_eq!(
            v["sha256"].as_str().unwrap(),
            lc("acc", "tr-1", TradeStatus::Matched).payload_sha256().unwrap()
        );

        // 重新 open：索引恢复，seq 连续接续
        let reopened = TradeLifecycleWal::open(&path).unwrap();
        assert_eq!(
            reopened.latest_status("acc", "tr-2"),
            Some(TradeStatus::Failed)
        );
        assert_eq!(
            reopened.append_event(&lc("acc", "tr-5", TradeStatus::Matched)).unwrap(),
            7
        );
    }

    #[test]
    fn test_lifecycle_wal_duplicate_and_late_matched_no_new_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lifecycle_dup.wal");
        let wal = TradeLifecycleWal::open(&path).unwrap();

        assert_eq!(
            wal.append_event(&lc("acc", "tr-1", TradeStatus::Matched)).unwrap(),
            1
        );
        let len_after_first = std::fs::metadata(&path).unwrap().len();
        assert_eq!(
            wal.append_event(&lc("acc", "tr-1", TradeStatus::Matched)).unwrap(),
            0
        );
        assert_eq!(std::fs::metadata(&path).unwrap().len(), len_after_first);

        assert_eq!(
            wal.append_event(&lc("acc", "tr-1", TradeStatus::Confirmed)).unwrap(),
            2
        );
        let len_after_confirm = std::fs::metadata(&path).unwrap().len();
        assert_eq!(
            wal.append_event(&lc("acc", "tr-1", TradeStatus::Confirmed)).unwrap(),
            0
        );
        // CONFIRMED 后迟到 MATCHED：幂等忽略，不写行
        assert_eq!(
            wal.append_event(&lc("acc", "tr-1", TradeStatus::Matched)).unwrap(),
            0
        );
        assert_eq!(std::fs::metadata(&path).unwrap().len(), len_after_confirm);

        // 首次直接 CONFIRMED 后迟到 MATCHED 同样不写
        assert_eq!(
            wal.append_event(&lc("acc", "tr-2", TradeStatus::Confirmed)).unwrap(),
            3
        );
        let len_after_direct = std::fs::metadata(&path).unwrap().len();
        assert_eq!(
            wal.append_event(&lc("acc", "tr-2", TradeStatus::Matched)).unwrap(),
            0
        );
        assert_eq!(std::fs::metadata(&path).unwrap().len(), len_after_direct);

        // 首次 FAILED 同态重复
        assert_eq!(
            wal.append_event(&lc("acc", "tr-3", TradeStatus::Failed)).unwrap(),
            4
        );
        assert_eq!(
            wal.append_event(&lc("acc", "tr-3", TradeStatus::Failed)).unwrap(),
            0
        );

        let rep = wal.replay_all().unwrap();
        assert_eq!(rep.total_records, 4);
        assert_eq!(rep.last_seq, 4);
        let latest = |t: &str| rep.latest_statuses.get(&("acc".to_string(), t.to_string())).copied();
        assert_eq!(latest("tr-1"), Some(TradeStatus::Confirmed));
        assert_eq!(latest("tr-2"), Some(TradeStatus::Confirmed));
        assert_eq!(latest("tr-3"), Some(TradeStatus::Failed));
        assert_eq!(std::fs::read_to_string(&path).unwrap().matches('\n').count(), 4);

        // 幂等调用不推进 seq
        assert_eq!(
            wal.append_event(&lc("acc", "tr-4", TradeStatus::Matched)).unwrap(),
            5
        );
    }

    #[test]
    fn test_lifecycle_wal_conflict_errors_without_polluting_file_or_seq() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lifecycle_conflict.wal");
        let wal = TradeLifecycleWal::open(&path).unwrap();

        assert_eq!(
            wal.append_event(&lc("acc", "tr-1", TradeStatus::Matched)).unwrap(),
            1
        );
        assert_eq!(
            wal.append_event(&lc("acc", "tr-1", TradeStatus::Confirmed)).unwrap(),
            2
        );
        let len_before = std::fs::metadata(&path).unwrap().len();

        // CONFIRMED -> FAILED 矛盾跃迁
        let err = wal
            .append_event(&lc("acc", "tr-1", TradeStatus::Failed))
            .unwrap_err();
        assert!(
            matches!(err, WalAppendError::Conflict(ref m) if m.contains("tr-1")),
            "err={err:?}"
        );
        assert_eq!(std::fs::metadata(&path).unwrap().len(), len_before);
        assert_eq!(wal.latest_status("acc", "tr-1"), Some(TradeStatus::Confirmed));
        assert_eq!(std::fs::read_to_string(&path).unwrap().matches('\n').count(), 2);

        // FAILED -> MATCHED / CONFIRMED 矛盾跃迁
        assert_eq!(
            wal.append_event(&lc("acc", "tr-2", TradeStatus::Failed)).unwrap(),
            3
        );
        let len_after_failed = std::fs::metadata(&path).unwrap().len();
        assert!(matches!(
            wal.append_event(&lc("acc", "tr-2", TradeStatus::Matched)),
            Err(WalAppendError::Conflict(_))
        ));
        assert!(matches!(
            wal.append_event(&lc("acc", "tr-2", TradeStatus::Confirmed)),
            Err(WalAppendError::Conflict(_))
        ));
        assert_eq!(std::fs::metadata(&path).unwrap().len(), len_after_failed);
        assert_eq!(wal.latest_status("acc", "tr-2"), Some(TradeStatus::Failed));

        // 首次 CONFIRMED 后 FAILED 矛盾
        assert_eq!(
            wal.append_event(&lc("acc", "tr-3", TradeStatus::Confirmed)).unwrap(),
            4
        );
        assert!(matches!(
            wal.append_event(&lc("acc", "tr-3", TradeStatus::Failed)),
            Err(WalAppendError::Conflict(_))
        ));

        // 校验失败（空 account/trade）不写、不推进
        let len_before_validation = std::fs::metadata(&path).unwrap().len();
        assert!(matches!(
            wal.append_event(&lc("", "tr-x", TradeStatus::Matched)),
            Err(WalAppendError::Validation(_))
        ));
        assert!(matches!(
            wal.append_event(&lc("acc", "   ", TradeStatus::Matched)),
            Err(WalAppendError::Validation(_))
        ));
        assert_eq!(std::fs::metadata(&path).unwrap().len(), len_before_validation);
        assert_eq!(wal.latest_status("", "tr-x"), None);

        let seq = wal
            .append_event(&lc("acc", "tr-5", TradeStatus::Matched))
            .unwrap();
        assert_eq!(seq, 5, "错误调用不得推进 seq");
        let rep = wal.replay_all().unwrap();
        assert_eq!(rep.total_records, 5);
        assert_eq!(rep.last_seq, 5);
        let latest = |t: &str| rep.latest_statuses.get(&("acc".to_string(), t.to_string())).copied();
        assert_eq!(latest("tr-1"), Some(TradeStatus::Confirmed));
        assert_eq!(latest("tr-2"), Some(TradeStatus::Failed));
        assert_eq!(latest("tr-3"), Some(TradeStatus::Confirmed));
    }

    #[test]
    fn test_lifecycle_wal_replay_rejects_tampering_and_bad_sequences() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lifecycle_good.wal");
        let wal = TradeLifecycleWal::open(&path).unwrap();
        wal.append_event(&lc("acc", "tr-1", TradeStatus::Matched))
            .unwrap();
        wal.append_event(&lc("acc", "tr-1", TradeStatus::Confirmed))
            .unwrap();
        drop(wal);
        let good = std::fs::read_to_string(&path).unwrap();
        assert_eq!(good.lines().count(), 2);

        let write_case = |name: &str, content: &[u8]| -> PathBuf {
            let p = dir.path().join(name);
            std::fs::write(&p, content).unwrap();
            p
        };

        // checksum 不匹配：篡改 payload.status 但保留旧 sha256
        let tampered = good.replace("\"status\":\"CONFIRMED\"", "\"status\":\"FAILED\"");
        assert_ne!(tampered, good);
        let p = write_case("bad_checksum.wal", tampered.as_bytes());
        assert!(matches!(
            replay_lifecycle_wal(&p),
            Err(WalReplayError::ChecksumMismatch { line: 2, .. })
        ));

        // 截断：缺少末尾换行
        let mut truncated = good.clone().into_bytes();
        truncated.pop();
        let p = write_case("truncated.wal", &truncated);
        assert!(matches!(
            replay_lifecycle_wal(&p),
            Err(WalReplayError::TruncatedRecord { line: 2, .. })
        ));

        // 非 UTF-8
        let p = write_case("bad_utf8.wal", &[0xff, 0xfe, b'\n']);
        assert!(matches!(
            replay_lifecycle_wal(&p),
            Err(WalReplayError::CorruptRecord { line: 1, .. })
        ));

        // seq 不连续（首行 seq 1 -> 2）
        let bad_seq = good.replacen("\"seq\":1", "\"seq\":2", 1);
        assert_ne!(bad_seq, good);
        let p = write_case("bad_seq.wal", bad_seq.as_bytes());
        match replay_lifecycle_wal(&p) {
            Err(WalReplayError::CorruptRecord { line: 1, reason }) => {
                assert!(reason.contains("seq"), "reason={reason}")
            }
            other => panic!("期望 seq 不连续 CorruptRecord，实际 {other:?}"),
        }

        // 未知版本（v 1 -> 99）
        let bad_version = good.replacen("\"v\":1", "\"v\":99", 1);
        assert_ne!(bad_version, good);
        let p = write_case("bad_version.wal", bad_version.as_bytes());
        match replay_lifecycle_wal(&p) {
            Err(WalReplayError::CorruptRecord { line: 1, reason }) => {
                assert!(reason.contains("版本"), "reason={reason}")
            }
            other => panic!("期望未知版本 CorruptRecord，实际 {other:?}"),
        }

        // 未知 status（MINED）→ 反序列化失败
        let bad_status = good.replace("\"status\":\"MATCHED\"", "\"status\":\"MINED\"");
        assert_ne!(bad_status, good);
        let p = write_case("bad_status.wal", bad_status.as_bytes());
        assert!(matches!(
            replay_lifecycle_wal(&p),
            Err(WalReplayError::CorruptRecord { line: 1, .. })
        ));

        // 打开已损坏文件必须 fail-closed
        let p = write_case("open_bad_checksum.wal", tampered.as_bytes());
        assert!(TradeLifecycleWal::open(&p).is_err());
    }

    #[test]
    fn test_lifecycle_wal_replay_rejects_conflicting_and_duplicate_records() {
        let dir = tempfile::tempdir().unwrap();

        // 矛盾跃迁：MATCHED -> CONFIRMED -> FAILED（checksum/seq 全部合法）
        let conflicting = format!(
            "{}{}{}",
            encode_lifecycle_line(1, &lc("acc", "tr-1", TradeStatus::Matched)),
            encode_lifecycle_line(2, &lc("acc", "tr-1", TradeStatus::Confirmed)),
            encode_lifecycle_line(3, &lc("acc", "tr-1", TradeStatus::Failed)),
        );
        let p = dir.path().join("conflict.wal");
        std::fs::write(&p, conflicting).unwrap();
        match replay_lifecycle_wal(&p) {
            Err(WalReplayError::ConflictingDuplicate {
                trade_id,
                first_seq,
                conflicting_seq,
                reason,
            }) => {
                assert_eq!(trade_id, "tr-1");
                assert_eq!(first_seq, 2);
                assert_eq!(conflicting_seq, 3);
                assert!(
                    reason.contains("CONFIRMED") && reason.contains("FAILED"),
                    "reason={reason}"
                );
            }
            other => panic!("期望 ConflictingDuplicate，实际 {other:?}"),
        }

        // 同态重复行：MATCHED -> CONFIRMED -> CONFIRMED
        let duplicate = format!(
            "{}{}{}",
            encode_lifecycle_line(1, &lc("acc", "tr-1", TradeStatus::Matched)),
            encode_lifecycle_line(2, &lc("acc", "tr-1", TradeStatus::Confirmed)),
            encode_lifecycle_line(3, &lc("acc", "tr-1", TradeStatus::Confirmed)),
        );
        let p = dir.path().join("duplicate.wal");
        std::fs::write(&p, duplicate).unwrap();
        assert!(matches!(
            replay_lifecycle_wal(&p),
            Err(WalReplayError::ConflictingDuplicate {
                conflicting_seq: 3,
                ..
            })
        ));

        // CONFIRMED 后迟到 MATCHED 也不应出现在持久 WAL 中
        let late = format!(
            "{}{}",
            encode_lifecycle_line(1, &lc("acc", "tr-1", TradeStatus::Confirmed)),
            encode_lifecycle_line(2, &lc("acc", "tr-1", TradeStatus::Matched)),
        );
        let p = dir.path().join("late.wal");
        std::fs::write(&p, late).unwrap();
        assert!(matches!(
            replay_lifecycle_wal(&p),
            Err(WalReplayError::ConflictingDuplicate {
                conflicting_seq: 2,
                ..
            })
        ));
    }

    #[test]
    fn test_lifecycle_wal_failure_rolls_back_without_polluting() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lifecycle_fail.wal");
        let wal = TradeLifecycleWal::open(&path).unwrap();

        // fsync 单次失败：回滚文件长度、不递增 seq、不更新索引
        wal.set_sync_policy(SyncPolicy::FailFsyncOnce);
        let err = wal
            .append_event(&lc("acc", "tr-1", TradeStatus::Matched))
            .unwrap_err();
        assert!(matches!(err, WalAppendError::FsyncFailed(_)), "err={err:?}");
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
        assert_eq!(wal.latest_status("acc", "tr-1"), None);
        assert_eq!(wal.replay_all().unwrap().total_records, 0);

        // 策略已恢复 Os：重试同笔得到 seq=1
        assert_eq!(
            wal.append_event(&lc("acc", "tr-1", TradeStatus::Matched)).unwrap(),
            1
        );
        let len_one = std::fs::metadata(&path).unwrap().len();

        // 磁盘满（模拟）：不写入、不推进 seq
        wal.set_sync_policy(SyncPolicy::FailDiskFullOnce);
        let err = wal
            .append_event(&lc("acc", "tr-1", TradeStatus::Confirmed))
            .unwrap_err();
        assert!(matches!(err, WalAppendError::DiskFull(_)), "err={err:?}");
        assert_eq!(std::fs::metadata(&path).unwrap().len(), len_one);
        assert_eq!(wal.latest_status("acc", "tr-1"), Some(TradeStatus::Matched));
        let rep = wal.replay_all().unwrap();
        assert_eq!(rep.total_records, 1);
        assert_eq!(rep.last_seq, 1);

        // FailFsyncAlways：已有记录场景写失败回滚到 len_one，不污染
        wal.set_sync_policy(SyncPolicy::FailFsyncAlways);
        let err = wal
            .append_event(&lc("acc", "tr-1", TradeStatus::Confirmed))
            .unwrap_err();
        assert!(matches!(err, WalAppendError::FsyncFailed(_)), "err={err:?}");
        assert_eq!(std::fs::metadata(&path).unwrap().len(), len_one);
        let rep = wal.replay_all().unwrap();
        assert_eq!(rep.total_records, 1);
        assert_eq!(rep.last_seq, 1);
        assert_eq!(
            rep.latest_statuses
                .get(&("acc".to_string(), "tr-1".to_string())),
            Some(&TradeStatus::Matched)
        );

        // 恢复 Os 后可正常追加 Confirmed，seq 必须接着 2
        wal.set_sync_policy(SyncPolicy::Os);
        assert_eq!(
            wal.append_event(&lc("acc", "tr-1", TradeStatus::Confirmed)).unwrap(),
            2
        );
        let rep = wal.replay_all().unwrap();
        assert_eq!(rep.total_records, 2);
        assert_eq!(rep.last_seq, 2);
        assert_eq!(
            rep.latest_statuses
                .get(&("acc".to_string(), "tr-1".to_string())),
            Some(&TradeStatus::Confirmed)
        );
    }
}
